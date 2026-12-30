//! The players' visibility (`server/player.qc`) and their frame's end
//! (`server/client.qc`).

use super::{arg, ent, float, vec3};
use crate::vm::{Rule, RuleEnv, RuleRun, Vm};
use rexuiz_game::quakec::{bitand, bitor, bound, max, scale, sub, vlen};
use std::cmp::Ordering;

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

/// `player_think` (`server/player.qc`), a player's frame before its
/// move: the view locked while the game is paused, the plugins' think
/// and the effects; a dead player's respawn steps (dying, dead,
/// respawnable when a button is pressed, then respawning once a
/// second) with the respawn countdown; a living one's body model,
/// weapons, regeneration and animation, the team damage running down,
/// a team kill's voice to the teammate who pushed and the automatic
/// taunts to the players who want them. Switched by
/// `sv_rust_player_think`.
pub(super) const PLAYER_THINK: Rule = Rule {
    function: "player_think",
    cvar: "sv_rust_player_think",
    code: 0x77ae2acd4565603a,
    parms: &[],
    returns: 0,
    fields: &[
        "v_angle",
        "lastV_angle",
        "angles",
        "fixangle",
        "deadflag",
        "button0",
        "button2",
        "button3",
        "death_time",
        "dmg_team",
        "teamkill_soundtime",
        "teamkill_soundsource",
        "pusher",
        "team",
        "cvar_cl_voice_directional",
        "playersound_teamshoot",
        "taunt_soundtime",
        "flags",
        "client_flags",
        "playersound_taunt",
        "cvar_cl_voice_directional_taunt_attenuation",
    ],
    globals: &[
        "self",
        "time",
        "frametime",
        "timeout_status",
        "DEAD_DYING",
        "DEAD_DEAD",
        "DEAD_RESPAWNABLE",
        "DEAD_RESPAWNING",
        "g_forced_respawn",
        "g_teamdamage_resetspeed",
        "msg_entity",
        "sv_taunt",
        "sv_autotaunt",
        "client_max_count",
        "MSG_ONE",
        "BUTTON_HOOK",
        "BUTTON_USE",
    ],
    calls: &[
        "plugin_chain_player_think",
        "player_effects",
        "player_body_animation",
        "player_respawn_countdown",
        "player_respawn",
        "player_body_model_setup",
        "weapon_frame",
        "akimbo_weapon_frame",
        "player_regen",
        "clienttype",
        "sound_random_by_str",
        "sound_to",
        "random",
        "nextent",
        "vm_num_for_edict",
        "bound",
    ],
    strings: &[],
    run: RuleRun::Acts(player_think),
};

/// `void(void)`. `self` is read again after each call, as the program
/// does.
fn player_think(env: &mut RuleEnv, _: &[[u32; 3]]) -> anyhow::Result<Option<[u32; 3]>> {
    const V_ANGLE: usize = 0;
    const LAST_V_ANGLE: usize = 1;
    const ANGLES: usize = 2;
    const FIXANGLE: usize = 3;
    const DEADFLAG: usize = 4;
    const BUTTON_ATCK: usize = 5;
    const BUTTON_JUMP: usize = 6;
    const BUTTON_ATCK2: usize = 7;
    const DEATH_TIME: usize = 8;
    const DMG_TEAM: usize = 9;
    const TEAMKILL_SOUNDTIME: usize = 10;
    const TEAMKILL_SOUNDSOURCE: usize = 11;
    const PUSHER: usize = 12;
    const TEAM: usize = 13;
    const VOICE_DIRECTIONAL: usize = 14;
    const PLAYERSOUND_TEAMSHOOT: usize = 15;
    const TAUNT_SOUNDTIME: usize = 16;
    const FLAGS: usize = 17;
    const CLIENT_FLAGS: usize = 18;
    const PLAYERSOUND_TAUNT: usize = 19;
    const TAUNT_ATTENUATION: usize = 20;

    const G_SELF: usize = 0;
    const G_TIME: usize = 1;
    const G_FRAMETIME: usize = 2;
    const G_TIMEOUT_STATUS: usize = 3;
    const G_DEAD_DYING: usize = 4;
    const G_DEAD_DEAD: usize = 5;
    const G_DEAD_RESPAWNABLE: usize = 6;
    const G_DEAD_RESPAWNING: usize = 7;
    const G_FORCED_RESPAWN: usize = 8;
    const G_TEAMDAMAGE_RESETSPEED: usize = 9;
    const G_MSG_ENTITY: usize = 10;
    const G_TAUNT: usize = 11;
    const G_AUTOTAUNT: usize = 12;
    const G_CLIENT_MAX_COUNT: usize = 13;
    const G_MSG_ONE: usize = 14;
    /// Field variables: which field is the hook button and which the use
    /// button, `button6` and `buttonuse` or swapped by
    /// `client_pre_think` for players who want them so.
    const G_BUTTON_HOOK: usize = 15;
    const G_BUTTON_USE: usize = 16;

    const F_PLUGIN_THINK: usize = 0;
    const F_EFFECTS: usize = 1;
    const F_BODY_ANIMATION: usize = 2;
    const F_RESPAWN_COUNTDOWN: usize = 3;
    const F_RESPAWN: usize = 4;
    const F_BODY_MODEL_SETUP: usize = 5;
    const F_WEAPON_FRAME: usize = 6;
    const F_AKIMBO_WEAPON_FRAME: usize = 7;
    const F_REGEN: usize = 8;
    const F_CLIENTTYPE: usize = 9;
    const F_SOUND_RANDOM: usize = 10;
    const F_SOUND_TO: usize = 11;
    const F_RANDOM: usize = 12;
    const F_NEXTENT: usize = 13;
    const F_NUM_FOR_EDICT: usize = 14;
    const F_BOUND: usize = 15;

    // The program's constants.
    /// `timeout_status` while the game is paused.
    const TIMEOUT_ACTIVE: f32 = 2.0;
    const CLIENTTYPE_REAL: f32 = 1.0;
    const FLAG_CLIENT: i32 = 8;
    const CLIENT_FLAG_AUTOTAUNT: i32 = 32;
    const CHAN_VOICE: f32 = 2.0;
    const VOL_BASEVOICE: f32 = 1.0;
    const ATTN_NONE: f32 = 0.0;
    /// `ATTN_MIN`, `ATTN_MAX`: `1 / 64`, `255 / 64`.
    const ATTN_MIN: f32 = 0.015625;
    const ATTN_MAX: f32 = 3.984375;

    let me = |env: &RuleEnv| env.global(G_SELF);
    let truth = |x: f32| Vm::truth(x.to_bits());

    // No turning around while the game is paused.
    if env.global_float(G_TIMEOUT_STATUS) == TIMEOUT_ACTIVE {
        let e = me(env);
        env.set_field_vec(e, V_ANGLE, env.field_vec(e, LAST_V_ANGLE)?)?;
        env.set_field_vec(e, ANGLES, env.field_vec(e, LAST_V_ANGLE)?)?;
        env.set_field_float(e, FIXANGLE, 1.0)?;
    }
    env.call(F_PLUGIN_THINK, &[])?;
    if env.global_true(G_FRAMETIME) {
        env.call(F_EFFECTS, &[])?;
    }

    // Really dead (`PLAYER_REALLY_DEAD`): dying to respawning.
    let deadflag = env.field_float(me(env), DEADFLAG)?;
    if deadflag > 0.0 && deadflag <= env.global_float(G_DEAD_RESPAWNING) {
        if env.global_true(G_FRAMETIME) {
            env.call(F_BODY_ANIMATION, &[])?;
        }
        let e = me(env);
        // Each button read only while none before it is pressed, as
        // the program's `||`; the hook and use buttons through their
        // field variables.
        let swappable = |env: &RuleEnv, k: usize| -> anyhow::Result<bool> {
            let ofs = env.global(k);
            match env.field_by_ofs(e, ofs)? {
                Some(v) => Ok(Vm::truth(v)),
                None => anyhow::bail!("player_think: field {ofs} past the entity's fields"),
            }
        };
        let pressed = env.field_true(e, BUTTON_ATCK)?
            || env.field_true(e, BUTTON_JUMP)?
            || env.field_true(e, BUTTON_ATCK2)?
            || swappable(env, G_BUTTON_HOOK)?
            || swappable(env, G_BUTTON_USE)?;
        let deadflag = env.field_float(e, DEADFLAG)?;
        if deadflag == env.global_float(G_DEAD_DYING) {
            if env.global_true(G_FORCED_RESPAWN) {
                env.set_field(e, DEADFLAG, env.global(G_DEAD_RESPAWNING))?;
            } else if !pressed {
                env.set_field(e, DEADFLAG, env.global(G_DEAD_DEAD))?;
            }
        } else if deadflag == env.global_float(G_DEAD_DEAD) {
            if pressed {
                env.set_field(e, DEADFLAG, env.global(G_DEAD_RESPAWNABLE))?;
            }
        } else if deadflag == env.global_float(G_DEAD_RESPAWNABLE) {
            if !pressed {
                env.set_field(e, DEADFLAG, env.global(G_DEAD_RESPAWNING))?;
            }
        } else if deadflag == env.global_float(G_DEAD_RESPAWNING) {
            // Tried again once a second.
            let time = env.global_float(G_TIME);
            if time > env.field_float(e, DEATH_TIME)? {
                env.set_field_float(e, DEATH_TIME, time + 1.0)?;
                env.call(F_RESPAWN, &[])?;
            }
        }
        env.call(F_RESPAWN_COUNTDOWN, &[])?;
        return Ok(Some([env.vm.globals[0]; 3]));
    }

    // Alive.
    env.call(F_BODY_MODEL_SETUP, &[])?;
    env.call(F_WEAPON_FRAME, &[])?;
    env.call(F_AKIMBO_WEAPON_FRAME, &[])?;
    if env.global_true(G_FRAMETIME) {
        env.call(F_REGEN, &[])?;
        env.call(F_BODY_ANIMATION, &[])?;
    }
    let e = me(env);
    let decay = env.global_float(G_TEAMDAMAGE_RESETSPEED) * env.global_float(G_FRAMETIME);
    let dmg_team = max(&[0.0, env.field_float(e, DMG_TEAM)? - decay]);
    env.set_field_float(e, DMG_TEAM, dmg_team)?;

    // A team kill's voice, from the victim (the sound source) to the
    // teammate who pushed it, for a moment the pusher's `pusher`.
    let teamkill = env.field_float(e, TEAMKILL_SOUNDTIME)?;
    if truth(teamkill) && env.global_float(G_TIME) > teamkill {
        env.set_field_float(e, TEAMKILL_SOUNDTIME, 0.0)?;
        let oldself = e;
        let source = env.field(e, TEAMKILL_SOUNDSOURCE)?;
        env.set_global(G_SELF, source);
        let oldpusher = env.field(source, PUSHER)?;
        env.set_field(source, PUSHER, oldself)?;
        let pusher = env.field(source, PUSHER)?;
        if Vm::truth(pusher) && env.field_float(pusher, TEAM)? == env.field_float(source, TEAM)? {
            env.set_global(G_MSG_ENTITY, pusher);
            let to = env.global(G_MSG_ENTITY);
            if f32::from_bits(env.call(F_CLIENTTYPE, &[ent(to)])?[0]) == CLIENTTYPE_REAL {
                let directional = env.field_float(env.global(G_MSG_ENTITY), VOICE_DIRECTIONAL)?;
                let attenuation = if directional == 1.0 {
                    Some(ATTN_MIN)
                } else if directional >= 0.0 {
                    Some(ATTN_NONE)
                } else {
                    None
                };
                if let Some(attenuation) = attenuation {
                    let me = me(env);
                    let sounds = env.field(me, PLAYERSOUND_TEAMSHOOT)?;
                    let sound = env.call(F_SOUND_RANDOM, &[[sounds, 0, 0]])?[0];
                    let me = env.global(G_SELF);
                    let one = env.global(G_MSG_ONE);
                    env.call(F_SOUND_TO, &[[one, 0, 0], ent(me), arg(CHAN_VOICE), [sound, 0, 0], arg(VOL_BASEVOICE), arg(attenuation)])?;
                }
            }
        }
        let source = me(env);
        env.set_field(source, PUSHER, oldpusher)?;
        env.set_global(G_SELF, oldself);
    }

    // The automatic taunts, to each real client whose taunt setting
    // beats the draw.
    let e = me(env);
    let taunt = env.field_float(e, TAUNT_SOUNDTIME)?;
    if truth(taunt) && env.global_float(G_TIME) > taunt {
        env.set_field_float(e, TAUNT_SOUNDTIME, 0.0)?;
        if env.global_true(G_TAUNT) && env.global_true(G_AUTOTAUNT) {
            let draw = f32::from_bits(env.call(F_RANDOM, &[])?[0]);
            env.set_global(G_MSG_ENTITY, 0);
            loop {
                let next = env.call(F_NEXTENT, &[ent(env.global(G_MSG_ENTITY))])?[0];
                env.set_global(G_MSG_ENTITY, next);
                if !Vm::truth(next) {
                    break;
                }
                let number = f32::from_bits(env.call(F_NUM_FOR_EDICT, &[ent(env.global(G_MSG_ENTITY))])?[0]);
                // `<=` as the program tests it: `NaN` ends the loop.
                if matches!(number.partial_cmp(&env.global_float(G_CLIENT_MAX_COUNT)), None | Some(Ordering::Greater)) {
                    break;
                }
                let to = env.global(G_MSG_ENTITY);
                if !truth(bitand(env.field_float(to, FLAGS)?, FLAG_CLIENT)) {
                    continue;
                }
                if f32::from_bits(env.call(F_CLIENTTYPE, &[ent(to)])?[0]) != CLIENTTYPE_REAL {
                    continue;
                }
                let to = env.global(G_MSG_ENTITY);
                // `<` as the program tests it: `NaN` skips the client.
                if !matches!(draw.partial_cmp(&bitand(env.field_float(to, CLIENT_FLAGS)?, CLIENT_FLAG_AUTOTAUNT)), Some(Ordering::Less)) {
                    continue;
                }
                let directional = env.field_float(to, VOICE_DIRECTIONAL)?;
                if directional >= 1.0 {
                    let sounds = env.field(me(env), PLAYERSOUND_TAUNT)?;
                    let sound = env.call(F_SOUND_RANDOM, &[[sounds, 0, 0]])?[0];
                    let wanted = env.field(env.global(G_MSG_ENTITY), TAUNT_ATTENUATION)?;
                    let attenuation = env.call(F_BOUND, &[arg(ATTN_MIN), [wanted, 0, 0], arg(ATTN_MAX)])?[0];
                    let one = env.global(G_MSG_ONE);
                    env.call(F_SOUND_TO, &[[one, 0, 0], ent(me(env)), arg(CHAN_VOICE), [sound, 0, 0], arg(VOL_BASEVOICE), [attenuation, 0, 0]])?;
                } else if directional >= 0.0 {
                    let sounds = env.field(me(env), PLAYERSOUND_TAUNT)?;
                    let sound = env.call(F_SOUND_RANDOM, &[[sounds, 0, 0]])?[0];
                    let one = env.global(G_MSG_ONE);
                    env.call(F_SOUND_TO, &[[one, 0, 0], ent(me(env)), arg(CHAN_VOICE), [sound, 0, 0], arg(VOL_BASEVOICE), arg(ATTN_NONE)])?;
                }
            }
        }
    }
    Ok(Some([env.vm.globals[0]; 3]))
}

/// `PlayerPreThink` (`server/client.qc`'s `client_pre_think`), the
/// engine's call for each client before its move: which fields are the
/// hook and use buttons (swapped for the players who want them so), the
/// start time and lead limit its HUD shows, a blocked spectator dropped,
/// then nothing more during the intermission; the time played counted,
/// the zoom and observer bits of `spectatee_status`, and the think of a
/// player (`player_think`, then a spectator's view of it), an observer
/// or a spectator. Switched by `sv_rust_pre_think`.
pub(super) const PLAYER_PRE_THINK: Rule = Rule {
    function: "PlayerPreThink",
    cvar: "sv_rust_pre_think",
    code: 0x660a2cf936052e28,
    parms: &[],
    returns: 0,
    fields: &["abilities", "buttonuse", "button6", "stat_map_starttime", "stat_leadlimit", "classname", "team", "deadflag", "play_time", "spectatee_status", "button4"],
    globals: &[
        "self",
        "time",
        "frametime",
        "client_ability_hookuseswap",
        "CLIENT_ABILITY_HOOKUSESWAP",
        "g_buttons_hookuse_swap",
        "BUTTON_HOOK",
        "BUTTON_USE",
        "warmup_active",
        "warmup_end",
        "map_starttime",
        "score_leadlimit",
        "spectator_block",
        "map_intermission_running",
        "DEAD_NO",
        "map_finished",
    ],
    calls: &["cvar", "client_check_spectator_block", "player_think", "spectator_player_think", "spectator_observer_think", "spectator_think"],
    strings: &["timelimit"],
    run: RuleRun::Acts(player_pre_think),
};

/// `void(void)`. `self` is read again after each call, as the program
/// does.
fn player_pre_think(env: &mut RuleEnv, _: &[[u32; 3]]) -> anyhow::Result<Option<[u32; 3]>> {
    const ABILITIES: usize = 0;
    const BUTTONUSE: usize = 1;
    const BUTTON6: usize = 2;
    const STAT_MAP_STARTTIME: usize = 3;
    const STAT_LEADLIMIT: usize = 4;
    const CLASSNAME: usize = 5;
    const TEAM: usize = 6;
    const DEADFLAG: usize = 7;
    const PLAY_TIME: usize = 8;
    const SPECTATEE_STATUS: usize = 9;
    const BUTTON_ZOOM: usize = 10;

    const G_SELF: usize = 0;
    const G_TIME: usize = 1;
    const G_FRAMETIME: usize = 2;
    const G_HOOKUSESWAP: usize = 3;
    const G_ABILITY_HOOKUSESWAP: usize = 4;
    const G_BUTTONS_SWAP: usize = 5;
    const G_BUTTON_HOOK: usize = 6;
    const G_BUTTON_USE: usize = 7;
    const G_WARMUP_ACTIVE: usize = 8;
    const G_WARMUP_END: usize = 9;
    const G_MAP_STARTTIME: usize = 10;
    const G_LEADLIMIT: usize = 11;
    const G_SPECTATOR_BLOCK: usize = 12;
    const G_INTERMISSION: usize = 13;
    const G_DEAD_NO: usize = 14;
    const G_MAP_FINISHED: usize = 15;

    const F_CVAR: usize = 0;
    const F_SPECTATOR_BLOCK: usize = 1;
    const F_PLAYER_THINK: usize = 2;
    const F_SPECTATOR_PLAYER_THINK: usize = 3;
    const F_SPECTATOR_OBSERVER_THINK: usize = 4;
    const F_SPECTATOR_THINK: usize = 5;

    const S_TIMELIMIT: usize = 0;

    // `spectatee_status`: the spectated client's number in the low byte,
    // zooming and observing above it.
    const SPECTATEE_NUMBER: i32 = 255;
    const SPECTATEE_ZOOM: f32 = 256.0;
    const SPECTATEE_OBSERVER: i32 = 512;

    let me = |env: &RuleEnv| env.global(G_SELF);
    let truth = |x: f32| Vm::truth(x.to_bits());

    // The hook and use buttons, swapped by the ability or for everyone.
    if env.global_true(G_HOOKUSESWAP) {
        let e = me(env);
        let wants = truth(bitand(env.field_float(e, ABILITIES)?, env.global_float(G_ABILITY_HOOKUSESWAP) as i32));
        if wants || env.global_true(G_BUTTONS_SWAP) {
            env.set_global(G_BUTTON_HOOK, env.field_ofs(BUTTONUSE));
            env.set_global(G_BUTTON_USE, env.field_ofs(BUTTON6));
        } else {
            env.set_global(G_BUTTON_HOOK, env.field_ofs(BUTTON6));
            env.set_global(G_BUTTON_USE, env.field_ofs(BUTTONUSE));
        }
    }
    // The start time the HUD counts from: during warmup, minus its end,
    // or minus the time limit in seconds.
    if env.global_true(G_FRAMETIME) {
        let e = me(env);
        if env.global_true(G_WARMUP_ACTIVE) {
            let start = if env.global_true(G_WARMUP_END) {
                0.0 - env.global_float(G_WARMUP_END)
            } else {
                let timelimit = f32::from_bits(env.call(F_CVAR, &[env.string(S_TIMELIMIT)])?[0]);
                (0.0 - timelimit) * 60.0
            };
            env.set_field_float(e, STAT_MAP_STARTTIME, start)?;
        } else {
            env.set_field(e, STAT_MAP_STARTTIME, env.global(G_MAP_STARTTIME))?;
        }
    }
    let e = me(env);
    env.set_field(e, STAT_LEADLIMIT, env.global(G_LEADLIMIT))?;
    // Only in server frames (`frametime` set), never in a move's.
    if env.global_true(G_SPECTATOR_BLOCK) && env.global_true(G_FRAMETIME) {
        env.call(F_SPECTATOR_BLOCK, &[])?;
    }
    if env.global_true(G_INTERMISSION) {
        return Ok(Some([env.vm.globals[0]; 3]));
    }
    // The time played: alive, in a running match.
    if env.global_true(G_FRAMETIME) {
        let e = me(env);
        let playing = env.field_is(e, CLASSNAME, b"player")? || env.field_float(e, TEAM)? > 0.0;
        if playing
            && env.field_float(e, DEADFLAG)? == env.global_float(G_DEAD_NO)
            && !env.global_true(G_MAP_FINISHED)
            && !env.global_true(G_WARMUP_ACTIVE)
            && env.global_float(G_TIME) > env.global_float(G_MAP_STARTTIME)
        {
            let played = env.field_float(e, PLAY_TIME)? + env.global_float(G_FRAMETIME);
            env.set_field_float(e, PLAY_TIME, played)?;
        }
    }
    let e = me(env);
    let status = bitand(env.field_float(e, SPECTATEE_STATUS)?, SPECTATEE_NUMBER);
    env.set_field_float(e, SPECTATEE_STATUS, status)?;
    if env.field_is(e, CLASSNAME, b"player")? {
        let zoom = if env.field_true(e, BUTTON_ZOOM)? { SPECTATEE_ZOOM } else { 0.0 };
        let status = bitor(env.field_float(e, SPECTATEE_STATUS)?, zoom as i32);
        env.set_field_float(e, SPECTATEE_STATUS, status)?;
        env.call(F_PLAYER_THINK, &[])?;
        env.call(F_SPECTATOR_PLAYER_THINK, &[])?;
    } else if env.field_is(e, CLASSNAME, b"observer")? {
        let status = bitor(env.field_float(e, SPECTATEE_STATUS)?, SPECTATEE_OBSERVER);
        env.set_field_float(e, SPECTATEE_STATUS, status)?;
        env.call(F_SPECTATOR_OBSERVER_THINK, &[])?;
    } else if env.field_is(e, CLASSNAME, b"spectator")? {
        env.call(F_SPECTATOR_THINK, &[])?;
    }
    Ok(Some([env.vm.globals[0]; 3]))
}

/// `player_body_animation` (`server/player/body.qc`), each frame of a
/// player's body: its weapon's idle animation, nothing for a dead or
/// gibbed body, the body's animation run on, nothing more while dead;
/// the body's weapon standing, then, unless an animation holds the
/// body, the jump, crouch or move animation from the keys (a move
/// counts past `20` of `x² + y²`). Switched by `sv_rust_body_animation`.
pub(super) const PLAYER_BODY_ANIMATION: Rule = Rule {
    function: "player_body_animation",
    cvar: "sv_rust_body_animation",
    code: 0x572b837b34b0411e,
    parms: &[],
    returns: 0,
    fields: &[
        "body",
        "weaponentity",
        "animstate_override",
        "anim_idle",
        "frame",
        "dead_frame",
        "deadflag",
        "anim_stand",
        "flags",
        "crouch",
        "movement",
        // Passed as field references, the animation to play.
        "anim_duckjump",
        "anim_jump",
        "anim_duckwalk",
        "anim_duckidle",
        "anim_run",
        "anim_runbackwards",
        "anim_straferight",
        "anim_strafeleft",
        "anim_forwardright",
        "anim_forwardleft",
        "anim_backright",
        "anim_backleft",
    ],
    globals: &["self", "DEAD_RESPAWNING"],
    calls: &["anim_set", "anim_update", "player_body_animation_set"],
    strings: &[],
    run: RuleRun::Acts(player_body_animation),
};

/// `void(void)`. `self` is read again after each call, as the program
/// does; the body (`b`) is the one read first.
fn player_body_animation(env: &mut RuleEnv, _: &[[u32; 3]]) -> anyhow::Result<Option<[u32; 3]>> {
    const BODY: usize = 0;
    const WEAPONENTITY: usize = 1;
    const ANIMSTATE_OVERRIDE: usize = 2;
    const ANIM_IDLE: usize = 3;
    const FRAME: usize = 4;
    const DEAD_FRAME: usize = 5;
    const DEADFLAG: usize = 6;
    const ANIM_STAND: usize = 7;
    const FLAGS: usize = 8;
    const CROUCH: usize = 9;
    const MOVEMENT: usize = 10;

    const ANIM_DUCKJUMP: usize = 11;
    const ANIM_JUMP: usize = 12;
    const ANIM_DUCKWALK: usize = 13;
    const ANIM_DUCKIDLE: usize = 14;
    const ANIM_RUN: usize = 15;
    const ANIM_RUNBACKWARDS: usize = 16;
    const ANIM_STRAFERIGHT: usize = 17;
    const ANIM_STRAFELEFT: usize = 18;
    const ANIM_FORWARDRIGHT: usize = 19;
    const ANIM_FORWARDLEFT: usize = 20;
    const ANIM_BACKRIGHT: usize = 21;
    const ANIM_BACKLEFT: usize = 22;

    const G_SELF: usize = 0;
    const G_DEAD_RESPAWNING: usize = 1;

    const F_ANIM_SET: usize = 0;
    const F_ANIM_UPDATE: usize = 1;
    const F_ANIMATION_SET: usize = 2;

    const FLAG_ONGROUND: i32 = 512;
    /// `x² + y²` of the keys past which the player moves.
    const MOVING: f32 = 20.0;

    let me = |env: &RuleEnv| env.global(G_SELF);
    // `anim_set(e, anim, TRUE, FALSE, FALSE)`.
    let anim_set = |env: &mut RuleEnv, e: u32, anim: [f32; 3]| -> anyhow::Result<()> {
        env.call(F_ANIM_SET, &[ent(e), vec3(anim), arg(1.0), arg(0.0), arg(0.0)])?;
        Ok(())
    };
    // `player_body_animation_set(self, anim, loop, override, FALSE, 2)`,
    // the animation a field reference: the program copies the vector
    // field's reference and its `_y` and `_z` parts' (offsets `+ 1` and
    // `+ 2`) into the argument.
    let play = |env: &mut RuleEnv, anim: usize, looped: bool| -> anyhow::Result<()> {
        let ofs = env.field_ofs(anim);
        let field = [ofs, ofs + 1, ofs + 2];
        let (looped, held) = if looped { (1.0, 0.0) } else { (0.0, 1.0) };
        env.call(F_ANIMATION_SET, &[ent(me(env)), field, arg(looped), arg(held), arg(0.0), arg(2.0)])?;
        Ok(())
    };

    let e = me(env);
    let b = env.field(e, BODY)?;
    let weapon = env.field(e, WEAPONENTITY)?;
    if Vm::truth(weapon) && !env.field_true(weapon, ANIMSTATE_OVERRIDE)? {
        let anim = env.field_vec(env.field(me(env), WEAPONENTITY)?, ANIM_IDLE)?;
        anim_set(env, weapon, anim)?;
    }
    // Dead or gibbed.
    if b == 0 || env.field_float(b, FRAME)? == env.field_float(b, DEAD_FRAME)? {
        return Ok(Some([env.vm.globals[0]; 3]));
    }
    env.call(F_ANIM_UPDATE, &[ent(b)])?;
    // Really dead (`PLAYER_REALLY_DEAD`).
    let deadflag = env.field_float(me(env), DEADFLAG)?;
    if deadflag > 0.0 && deadflag <= env.global_float(G_DEAD_RESPAWNING) {
        return Ok(Some([env.vm.globals[0]; 3]));
    }
    let weapon = env.field(b, WEAPONENTITY)?;
    if Vm::truth(weapon) {
        if !env.field_true(weapon, ANIMSTATE_OVERRIDE)? {
            let anim = env.field_vec(me(env), ANIM_STAND)?;
            anim_set(env, weapon, anim)?;
        }
        let weapon = env.field(b, WEAPONENTITY)?;
        env.call(F_ANIM_UPDATE, &[ent(weapon)])?;
    }
    if env.field_true(b, ANIMSTATE_OVERRIDE)? {
        return Ok(Some([env.vm.globals[0]; 3]));
    }
    let e = me(env);
    let flags = env.field_float(e, FLAGS)?;
    if !Vm::truth(bitand(flags, FLAG_ONGROUND).to_bits()) {
        let anim = if env.field_true(e, CROUCH)? { ANIM_DUCKJUMP } else { ANIM_JUMP };
        play(env, anim, false)?;
        return Ok(Some([env.vm.globals[0]; 3]));
    }
    let m = env.field_vec(e, MOVEMENT)?;
    let moving = m[0] * m[0] + m[1] * m[1] > MOVING;
    let anim = if env.field_true(e, CROUCH)? {
        if moving { ANIM_DUCKWALK } else { ANIM_DUCKIDLE }
    } else if moving {
        let (x, y) = (m[0], m[1]);
        if x > 0.0 && y == 0.0 {
            ANIM_RUN
        } else if x < 0.0 && y == 0.0 {
            ANIM_RUNBACKWARDS
        } else if x == 0.0 && y > 0.0 {
            ANIM_STRAFERIGHT
        } else if x == 0.0 && y < 0.0 {
            ANIM_STRAFELEFT
        } else if x > 0.0 && y > 0.0 {
            ANIM_FORWARDRIGHT
        } else if x > 0.0 && y < 0.0 {
            ANIM_FORWARDLEFT
        } else if x < 0.0 && y > 0.0 {
            ANIM_BACKRIGHT
        } else if x < 0.0 && y < 0.0 {
            ANIM_BACKLEFT
        } else {
            ANIM_RUN
        }
    } else {
        ANIM_IDLE
    };
    play(env, anim, true)?;
    Ok(Some([env.vm.globals[0]; 3]))
}

/// `player_body_model_setup` (`server/player/body.qc`), each frame of a
/// living player: the forced colour (by team, `-1` for the team's own,
/// below `-1` none), a new player model checked and loaded (its levels
/// of detail, the box kept) and a new skin, the species and hat set up
/// again when either changed, the colours a plugin may change, then
/// the body's and its weapons' skin, colour map and colour (the team's,
/// times `g_player_brightness`, none when white). Switched by
/// `sv_rust_body_model_setup`.
pub(super) const PLAYER_BODY_MODEL_SETUP: Rule = Rule {
    function: "player_body_model_setup",
    cvar: "sv_rust_body_model_setup",
    code: 0x0341_c933_6e68_4d8a,
    parms: &[],
    returns: 0,
    fields: &[
        "team",
        "playermodel",
        "body",
        "playermodel_save",
        "mins",
        "maxs",
        "skinindex",
        "playerskin",
        "clientcolors",
        "skin",
        "weaponentity",
        "exteriorweaponentity",
        "colormap",
        "usecolormod",
        "colormod",
    ],
    globals: &[
        "self",
        "team_teams",
        "COLOR_TEAM1",
        "COLOR_TEAM2",
        "COLOR_TEAM3",
        "COLOR_TEAM4",
        "g_player_forcecolor_red",
        "g_player_forcecolor_blue",
        "g_player_forcecolor_yellow",
        "g_player_forcecolor_pink",
        "g_player_forcecolor",
        "g_player_brightness",
    ],
    calls: &[
        "player_body_model_check",
        "player_body_setup_lod",
        "setsize",
        "str_unzone_ifneeded",
        "str_zone_ifneeded",
        "vm_stof",
        "player_body_allowed_skin",
        "player_species_setup",
        "hat_attach",
        "plugin_chain_player_colors_mod",
        "player_set_colors",
        "team_colormod",
    ],
    strings: &["", "models/player/nexus.zym"],
    run: RuleRun::Acts(player_body_model_setup),
};

/// `void(void)`. `self` and its `body` are read again after each call,
/// as the program does; strings compare by their text.
fn player_body_model_setup(env: &mut RuleEnv, _: &[[u32; 3]]) -> anyhow::Result<Option<[u32; 3]>> {
    const TEAM: usize = 0;
    const PLAYERMODEL: usize = 1;
    const BODY: usize = 2;
    const PLAYERMODEL_SAVE: usize = 3;
    const MINS: usize = 4;
    const MAXS: usize = 5;
    const SKININDEX: usize = 6;
    const PLAYERSKIN: usize = 7;
    const CLIENTCOLORS: usize = 8;
    const SKIN: usize = 9;
    const WEAPONENTITY: usize = 10;
    const EXTERIORWEAPONENTITY: usize = 11;
    const COLORMAP: usize = 12;
    const USECOLORMOD: usize = 13;
    const COLORMOD: usize = 14;

    const G_SELF: usize = 0;
    const G_TEAM_TEAMS: usize = 1;
    const G_COLOR_TEAM1: usize = 2;
    const G_COLOR_TEAM2: usize = 3;
    const G_COLOR_TEAM3: usize = 4;
    const G_COLOR_TEAM4: usize = 5;
    const G_FORCECOLOR_RED: usize = 6;
    const G_FORCECOLOR_BLUE: usize = 7;
    const G_FORCECOLOR_YELLOW: usize = 8;
    const G_FORCECOLOR_PINK: usize = 9;
    const G_FORCECOLOR: usize = 10;
    const G_BRIGHTNESS: usize = 11;

    const F_MODEL_CHECK: usize = 0;
    const F_SETUP_LOD: usize = 1;
    const F_SETSIZE: usize = 2;
    const F_UNZONE: usize = 3;
    const F_ZONE: usize = 4;
    const F_STOF: usize = 5;
    const F_ALLOWED_SKIN: usize = 6;
    const F_SPECIES_SETUP: usize = 7;
    const F_HAT_ATTACH: usize = 8;
    const F_COLORS_MOD: usize = 9;
    const F_SET_COLORS: usize = 10;
    const F_TEAM_COLORMOD: usize = 11;

    const S_EMPTY: usize = 0;
    const S_NEXUS: usize = 1;

    /// The Nexus model's full-bright skins (3 to 5), shown as skin 6 in
    /// team games.
    const NEXUS_FULLBRIGHT: (f32, f32) = (3.0, 5.0);
    const NEXUS_TEAM_SKIN: f32 = 6.0;
    const WHITE: [f32; 3] = [1.0, 1.0, 1.0];

    let me = |env: &RuleEnv| env.global(G_SELF);
    let body = |env: &RuleEnv| -> anyhow::Result<u32> { env.field(env.global(G_SELF), BODY) };
    // `==` on strings: their texts.
    let same = |env: &RuleEnv, a: u32, b: u32| env.vm.string(a as i32) == env.vm.string(b as i32);
    let empty = |env: &RuleEnv, a: u32| env.vm.string(a as i32).is_empty();

    // The forced colour: the team's setting, `-1` for the team's own
    // colour, the general one outside team games.
    let forcecolor = if env.global_float(G_TEAM_TEAMS) > 1.0 {
        let team = env.field_float(me(env), TEAM)?;
        let setting = if team == env.global_float(G_COLOR_TEAM1) {
            G_FORCECOLOR_RED
        } else if team == env.global_float(G_COLOR_TEAM2) {
            G_FORCECOLOR_BLUE
        } else if team == env.global_float(G_COLOR_TEAM3) {
            G_FORCECOLOR_YELLOW
        } else if team == env.global_float(G_COLOR_TEAM4) {
            G_FORCECOLOR_PINK
        } else {
            G_FORCECOLOR
        };
        let mut f = env.global(setting);
        if f32::from_bits(f) < 0.0 {
            f = ((env.field_float(me(env), TEAM)? - 1.0) * 17.0).to_bits();
        }
        f
    } else {
        env.global(G_FORCECOLOR)
    };

    // A new model: checked, then loaded unless the body has it.
    let mut changed = false;
    let e = me(env);
    let model = env.field(e, PLAYERMODEL)?;
    let wanted = !empty(env, model) && !same(env, env.field(body(env)?, PLAYERMODEL)?, model);
    if wanted || empty(env, env.field(body(env)?, PLAYERMODEL)?) {
        let e = me(env);
        let model = env.field(e, PLAYERMODEL)?;
        let name = if empty(env, model) { env.field(e, PLAYERMODEL_SAVE)? } else { model };
        let checked = env.call(F_MODEL_CHECK, &[[name, 0, 0]])?[0];
        env.set_field(e, PLAYERMODEL, checked)?;
        let e = me(env);
        if !same(env, env.field(e, PLAYERMODEL)?, env.field(body(env)?, PLAYERMODEL)?) {
            let (m1, m2) = (env.field_vec(e, MINS)?, env.field_vec(e, MAXS)?);
            let model = env.field(e, PLAYERMODEL)?;
            env.call(F_SETUP_LOD, &[[model, 0, 0]])?;
            env.call(F_SETSIZE, &[ent(me(env)), vec3(m1), vec3(m2)])?;
            let e = me(env);
            changed = !same(env, env.field(e, PLAYERMODEL_SAVE)?, env.field(e, PLAYERMODEL)?);
        }
        let e = me(env);
        if !empty(env, env.field(e, PLAYERMODEL)?) {
            env.call(F_UNZONE, &[[env.field(e, PLAYERMODEL_SAVE)?, 0, 0]])?;
            let e = me(env);
            let zoned = env.call(F_ZONE, &[[env.field(e, PLAYERMODEL)?, 0, 0]])?[0];
            env.set_field(e, PLAYERMODEL_SAVE, zoned)?;
            env.set_field(e, PLAYERMODEL, env.string(S_EMPTY)[0])?;
        }
    } else if !empty(env, env.field(me(env), PLAYERMODEL)?) {
        env.set_field(me(env), PLAYERMODEL, env.string(S_EMPTY)[0])?;
    }

    // A new skin, allowed for the model.
    let e = me(env);
    let oldskin = env.field_float(e, SKININDEX)?;
    if !empty(env, env.field(e, PLAYERSKIN)?) {
        let model = env.field(e, PLAYERMODEL_SAVE)?;
        let number = env.call(F_STOF, &[[env.field(e, PLAYERSKIN)?, 0, 0]])?[0];
        let skin = env.call(F_ALLOWED_SKIN, &[[model, 0, 0], [number, 0, 0]])?[0];
        env.set_field(e, SKININDEX, skin)?;
        env.set_field(me(env), PLAYERSKIN, env.string(S_EMPTY)[0])?;
    }
    let e = me(env);
    if env.global_true(G_TEAM_TEAMS) && same(env, env.field(body(env)?, PLAYERMODEL)?, env.string(S_NEXUS)[0]) {
        let skin = env.field_float(e, SKININDEX)?;
        if skin >= NEXUS_FULLBRIGHT.0 && skin <= NEXUS_FULLBRIGHT.1 {
            env.set_field_float(e, SKININDEX, NEXUS_TEAM_SKIN)?;
        }
    }
    if changed || oldskin != env.field_float(me(env), SKININDEX)? {
        env.call(F_SPECIES_SETUP, &[])?;
        env.call(F_HAT_ATTACH, &[ent(me(env))])?;
    }

    // The colours, a plugin having its say.
    if f32::from_bits(forcecolor) > -2.0 {
        let colors = env.call(F_COLORS_MOD, &[[forcecolor, 0, 0]])?[0];
        let e = me(env);
        if env.field_float(e, CLIENTCOLORS)? != f32::from_bits(colors) {
            env.call(F_SET_COLORS, &[ent(e), [colors, 0, 0]])?;
        }
    }

    // The body's skin, and its weapons'.
    let e = me(env);
    let b = body(env)?;
    let skin = env.field(e, SKININDEX)?;
    if env.field_float(b, SKIN)? != f32::from_bits(skin) {
        env.set_field(b, SKIN, skin)?;
        let weapon = env.field(b, WEAPONENTITY)?;
        if Vm::truth(weapon) {
            env.set_field(weapon, SKIN, skin)?;
            let exterior = env.field(b, EXTERIORWEAPONENTITY)?;
            if Vm::truth(exterior) {
                env.set_field(exterior, SKIN, skin)?;
            }
        }
    }

    // The body's colour map and colour: the team's, times the
    // brightness (0 taken as 1), or white times the brightness; white
    // is none.
    let b = body(env)?;
    let colormap = env.field(e, COLORMAP)?;
    if env.field_float(b, COLORMAP)? != f32::from_bits(colormap) {
        env.set_field(b, COLORMAP, colormap)?;
        if env.global_true(G_TEAM_TEAMS) && env.field_true(b, USECOLORMOD)? {
            let team = env.field(e, TEAM)?;
            // Stored on the body read before the call, as the program
            // takes the field's address first.
            let colormod = env.call(F_TEAM_COLORMOD, &[[team, 0, 0]])?;
            env.set_field_vec(b, COLORMOD, colormod.map(f32::from_bits))?;
            let b = body(env)?;
            if env.field_vec(b, COLORMOD)? == [0.0; 3] {
                env.set_field_vec(b, COLORMOD, WHITE)?;
            }
            let brightness = if env.global_true(G_BRIGHTNESS) { env.global_float(G_BRIGHTNESS) } else { 1.0 };
            env.set_field_vec(b, COLORMOD, scale(env.field_vec(b, COLORMOD)?, brightness))?;
        } else {
            env.set_field_vec(b, COLORMOD, scale(WHITE, env.global_float(G_BRIGHTNESS)))?;
        }
        let b = body(env)?;
        if env.field_vec(b, COLORMOD)? == WHITE {
            env.set_field_vec(b, COLORMOD, [0.0; 3])?;
        }
        let weapon = env.field(b, WEAPONENTITY)?;
        if Vm::truth(weapon) {
            env.set_field(weapon, COLORMAP, env.field(b, COLORMAP)?)?;
            env.set_field_vec(weapon, COLORMOD, env.field_vec(b, COLORMOD)?)?;
            let exterior = env.field(b, EXTERIORWEAPONENTITY)?;
            if Vm::truth(exterior) {
                env.set_field_vec(exterior, COLORMOD, env.field_vec(b, COLORMOD)?)?;
            }
        }
    }
    Ok(Some([env.vm.globals[0]; 3]))
}

/// `player_body_animation_set` (`server/player/body.qc`): player `e`'s
/// animation, its field `anim` (shifted by `akimbo_animation_shift`
/// frames while akimbo), set on its body: with a separate torso (the
/// body's `weaponentity`), on the torso (`torsolegs & 1`) and the legs
/// (`& 2`) as asked; else on the whole body. Nothing without a body.
/// Switched by `sv_rust_body_animation_set`.
pub(super) const PLAYER_BODY_ANIMATION_SET: Rule = Rule {
    function: "player_body_animation_set",
    cvar: "sv_rust_body_animation_set",
    code: 0xc5eda63b487538f8,
    // A `.vector` parameter takes 3 slots, its field's reference first.
    parms: &[1, 3, 1, 1, 1, 1],
    returns: 0,
    fields: &["body", "akimbo_animation_shift", "weaponentity"],
    globals: &[],
    calls: &["akimbo_active", "anim_set"],
    strings: &[],
    run: RuleRun::Acts(player_body_animation_set),
};

/// `void(entity e, .vector anim, float looping, float override, float
/// restart, float torsolegs)`. The flags pass on as given, bit for bit.
fn player_body_animation_set(env: &mut RuleEnv, a: &[[u32; 3]]) -> anyhow::Result<Option<[u32; 3]>> {
    const BODY: usize = 0;
    const AKIMBO_ANIMATION_SHIFT: usize = 1;
    const WEAPONENTITY: usize = 2;
    const F_AKIMBO_ACTIVE: usize = 0;
    const F_ANIM_SET: usize = 1;
    const TORSO: i32 = 1;
    const LEGS: i32 = 2;

    let e = a[0][0];
    if !Vm::truth(env.field(e, BODY)?) {
        return Ok(Some([env.vm.globals[0]; 3]));
    }
    // The vector field `anim` refers to, its 3 slots.
    let ofs = a[1][0];
    let mut anim = [0u32; 3];
    for (i, slot) in anim.iter_mut().enumerate() {
        *slot = env.field_by_ofs(e, ofs + i as u32)?.ok_or_else(|| anyhow::anyhow!("player_body_animation_set: field {ofs} past the entity's fields"))?;
    }
    if env.field_true(e, AKIMBO_ANIMATION_SHIFT)? && Vm::truth(env.call(F_AKIMBO_ACTIVE, &[ent(e)])?[0]) {
        anim[0] = (f32::from_bits(anim[0]) + env.field_float(e, AKIMBO_ANIMATION_SHIFT)?).to_bits();
    }
    let flags = [[a[2][0], 0, 0], [a[3][0], 0, 0], [a[4][0], 0, 0]];
    let set = |env: &mut RuleEnv, target: u32| -> anyhow::Result<()> {
        env.call(F_ANIM_SET, &[ent(target), anim, flags[0], flags[1], flags[2]])?;
        Ok(())
    };
    let torsolegs = f32::from_bits(a[5][0]);
    let body = env.field(e, BODY)?;
    if Vm::truth(env.field(body, WEAPONENTITY)?) {
        if bitand(torsolegs, TORSO) != 0.0 {
            let torso = env.field(env.field(e, BODY)?, WEAPONENTITY)?;
            set(env, torso)?;
            if bitand(torsolegs, LEGS) != 0.0 {
                set(env, env.field(e, BODY)?)?;
            }
        } else if bitand(torsolegs, LEGS) != 0.0 {
            set(env, env.field(e, BODY)?)?;
        }
    } else {
        set(env, env.field(e, BODY)?)?;
    }
    Ok(Some([env.vm.globals[0]; 3]))
}

/// `player_effects` (`server/player.qc`), each frame of a living player:
/// its body's `.body` keeps the teleport bit, then burning and the
/// plugins add effects, full bright with `g_fullbrightplayers` and the
/// spawn shield's glow (once the match started, without
/// `g_spawnfrags`). The body and its weapons show them (keeping their
/// own restart-animation bit), the body or its torso leaning with the
/// view's pitch up to `g_player_body_pitch_maxangle`, the body's `.body`
/// takes the model flags (the rocket trail), and the player itself keeps
/// only the teleport bit. Nothing without a body. Switched by
/// `sv_rust_player_effects`.
pub(super) const PLAYER_EFFECTS: Rule = Rule {
    function: "player_effects",
    cvar: "sv_rust_player_effects",
    code: 0x7127a59debb0bfc8,
    parms: &[],
    returns: 0,
    fields: &["body", "effects", "weaponentity", "angles", "v_angle", "exteriorweaponentity", "modelflags", "spawnshieldtime"],
    globals: &["self", "g_fullbrightplayers", "g_spawnfrags", "g_player_body_pitch_maxangle", "time", "map_starttime"],
    calls: &["fire_apply_effect", "plugin_chain_player_effects"],
    strings: &[],
    run: RuleRun::Acts(player_effects),
};

/// `void(void)`. `self` is read again after each call; the body (`b`)
/// is the one read first. A write into the world (a body without its
/// `.body`) goes through as the program's does (with no warning here).
fn player_effects(env: &mut RuleEnv, _: &[[u32; 3]]) -> anyhow::Result<Option<[u32; 3]>> {
    const BODY: usize = 0;
    const EFFECTS: usize = 1;
    const WEAPONENTITY: usize = 2;
    const ANGLES: usize = 3;
    const V_ANGLE: usize = 4;
    const EXTERIORWEAPONENTITY: usize = 5;
    const MODELFLAGS: usize = 6;
    const SPAWNSHIELDTIME: usize = 7;
    const G_SELF: usize = 0;
    const G_FULLBRIGHTPLAYERS: usize = 1;
    const G_SPAWNFRAGS: usize = 2;
    const G_PITCH_MAXANGLE: usize = 3;
    const G_TIME: usize = 4;
    const G_MAP_STARTTIME: usize = 5;
    const F_FIRE_APPLY_EFFECT: usize = 0;
    const F_PLUGIN_EFFECTS: usize = 1;

    const EF_TELEPORT_BIT: i32 = 1 << 21;
    const EF_RESTARTANIM_BIT: i32 = 1 << 20;
    const EF_FULLBRIGHT: i32 = 512;
    /// `VM_EF_ADDITIVE | VM_EF_FULLBRIGHT`.
    const EF_SPAWNSHIELD: i32 = 32 | 512;
    /// `1 / 90` as FTEQCC folds `x / 90` into `x * (1 / 90)`.
    const INV_90: f32 = 1.0 / 90.0;

    let me = |env: &RuleEnv| env.global(G_SELF);
    let e = me(env);
    let b = env.field(e, BODY)?;
    let teleport = bitand(env.field_float(e, EFFECTS)?, EF_TELEPORT_BIT);
    if !Vm::truth(b) {
        return Ok(Some([env.vm.globals[0]; 3]));
    }
    env.set_field_float(env.field(b, BODY)?, EFFECTS, teleport)?;
    env.call(F_FIRE_APPLY_EFFECT, &[ent(me(env))])?;
    env.call(F_PLUGIN_EFFECTS, &[])?;
    if env.global_true(G_FULLBRIGHTPLAYERS) {
        let e = me(env);
        env.set_field_float(e, EFFECTS, bitor(env.field_float(e, EFFECTS)?, EF_FULLBRIGHT))?;
    }
    if !env.global_true(G_SPAWNFRAGS) {
        let time = env.global_float(G_TIME);
        let e = me(env);
        if time >= env.global_float(G_MAP_STARTTIME) && time < env.field_float(e, SPAWNSHIELDTIME)? {
            env.set_field_float(e, EFFECTS, bitor(env.field_float(e, EFFECTS)?, EF_SPAWNSHIELD))?;
        }
    }
    // Each part shows the player's effects and keeps its own restart bit.
    let show = |env: &mut RuleEnv, part: u32| -> anyhow::Result<()> {
        let effects = env.field_float(env.global(G_SELF), EFFECTS)?;
        let own = bitand(env.field_float(part, EFFECTS)?, EF_RESTARTANIM_BIT);
        env.set_field_float(part, EFFECTS, bitor(effects, own as i32))
    };
    // The lean: `bound(-max, (-max / 90) * pitch, max)`, `-max` as the
    // program computes it (`0 - max`, so `+0` for `0`).
    let lean = |env: &RuleEnv| -> anyhow::Result<u32> {
        let max = env.global_float(G_PITCH_MAXANGLE);
        let pitch = env.field_float(env.global(G_SELF), V_ANGLE)?;
        Ok(bound(0.0 - max, (0.0 - max) * INV_90 * pitch, max).to_bits())
    };
    show(env, b)?;
    let torso = env.field(b, WEAPONENTITY)?;
    if Vm::truth(torso) {
        let lean = lean(env)?;
        env.set_field(torso, ANGLES, lean)?;
        show(env, env.field(b, WEAPONENTITY)?)?;
        let exterior = env.field(b, EXTERIORWEAPONENTITY)?;
        if Vm::truth(exterior) {
            show(env, exterior)?;
        }
    } else {
        let lean = lean(env)?;
        env.set_field(b, ANGLES, lean)?;
    }
    let e = me(env);
    env.set_field(env.field(b, BODY)?, MODELFLAGS, env.field(e, MODELFLAGS)?)?;
    env.set_field_float(e, EFFECTS, teleport)?;
    Ok(Some([env.vm.globals[0]; 3]))
}

/// `player_respawn_countdown` (`server/player.qc`), each frame of a dead
/// player: the whole seconds left before respawning (`death_time`), each
/// one announced once (`announcer/robotic/N.wav`) when it is still the
/// same half a second later, so that two counts do not overlap. Nothing
/// for a living player or once the time is up. Switched by
/// `sv_rust_respawn_countdown`.
pub(super) const PLAYER_RESPAWN_COUNTDOWN: Rule = Rule {
    function: "player_respawn_countdown",
    cvar: "sv_rust_respawn_countdown",
    code: 0x791ff89ade83008e,
    parms: &[],
    returns: 0,
    fields: &["deadflag", "death_time", "respawn_countdown"],
    globals: &["self", "DEAD_NO", "time"],
    calls: &["vm_ftos", "vm_strcat", "announce"],
    strings: &["announcer/robotic/", ".wav", ""],
    run: RuleRun::Acts(player_respawn_countdown),
};

/// `void(void)`. `ceil` is exact on a float, as the builtin's.
fn player_respawn_countdown(env: &mut RuleEnv, _: &[[u32; 3]]) -> anyhow::Result<Option<[u32; 3]>> {
    const DEADFLAG: usize = 0;
    const DEATH_TIME: usize = 1;
    const RESPAWN_COUNTDOWN: usize = 2;
    const G_SELF: usize = 0;
    const G_DEAD_NO: usize = 1;
    const G_TIME: usize = 2;
    const F_FTOS: usize = 0;
    const F_STRCAT: usize = 1;
    const F_ANNOUNCE: usize = 2;
    const S_ANNOUNCER: usize = 0;
    const S_WAV: usize = 1;
    const S_EMPTY: usize = 2;
    /// How long a count must stay the same to be announced (seconds).
    const SAME_FOR: f32 = 0.5;

    let e = env.global(G_SELF);
    if env.field_float(e, DEADFLAG)? == env.global_float(G_DEAD_NO) {
        return Ok(Some([env.vm.globals[0]; 3]));
    }
    let time = env.global_float(G_TIME);
    let number = (env.field_float(e, DEATH_TIME)? - time).ceil();
    if number <= 0.0 {
        return Ok(Some([env.vm.globals[0]; 3]));
    }
    if number <= env.field_float(e, RESPAWN_COUNTDOWN)? {
        env.set_field_float(e, RESPAWN_COUNTDOWN, number - 1.0)?;
        if (env.field_float(e, DEATH_TIME)? - (time + SAME_FOR)).ceil() == number {
            let text = env.call(F_FTOS, &[arg(number)])?;
            let sound = env.call(F_STRCAT, &[env.string(S_ANNOUNCER), text, env.string(S_WAV)])?;
            let empty = env.string(S_EMPTY);
            env.call(F_ANNOUNCE, &[ent(env.global(G_SELF)), sound, empty])?;
        }
    }
    Ok(Some([env.vm.globals[0]; 3]))
}

/// `player_post_think` (`server/player.qc`): at the end of a player's
/// frame its body's body (the model the others see) takes the player's
/// place, angles, effects, health, armour and size; then, out of the
/// intermission, the keys it holds (`pressedkeys`: forward 1, backward
/// 2, left 4, right 8, jump 16, crouch 32, attack 64, second attack
/// 128) from its movement and buttons. Switched by `sv_rust_post_think`
/// with `PlayerPostThink`.
pub(super) const PLAYER_POST_THINK_BODY: Rule = Rule {
    function: "player_post_think",
    cvar: "sv_rust_post_think",
    code: 0x80164e4c26750016,
    parms: &[],
    returns: 0,
    fields: &["body", "origin", "angles", "effects", "health", "armorvalue", "mins", "maxs", "pressedkeys", "movement", "movement_y", "button2", "button5", "button0", "button3"],
    globals: &["self", "map_intermission_running"],
    calls: &["setorigin", "setsize"],
    strings: &[],
    run: RuleRun::Acts(player_post_think_body),
};

/// `void()`.
fn player_post_think_body(env: &mut RuleEnv, _: &[[u32; 3]]) -> anyhow::Result<Option<[u32; 3]>> {
    const BODY: usize = 0;
    const ORIGIN: usize = 1;
    const ANGLES: usize = 2;
    const EFFECTS: usize = 3;
    const HEALTH: usize = 4;
    const ARMORVALUE: usize = 5;
    const MINS: usize = 6;
    const MAXS: usize = 7;
    const PRESSEDKEYS: usize = 8;
    const MOVEMENT: usize = 9;
    const MOVEMENT_Y: usize = 10;
    const G_SELF: usize = 0;
    const G_INTERMISSION: usize = 1;
    const F_SETORIGIN: usize = 0;
    const F_SETSIZE: usize = 1;
    /// `BUTTON_JUMP`, `BUTTON_CROUCH`, `BUTTON_ATCK`, `BUTTON_ATCK2`
    /// (their fields' places) and their keys.
    const BUTTONS: [(usize, i32); 4] = [(11, 16), (12, 32), (13, 64), (14, 128)];
    let done = Ok(Some([env.vm.globals[0]; 3]));
    let me = env.global(G_SELF);
    let bb = env.field(env.field(me, BODY)?, BODY)?;
    if Vm::truth(bb) {
        env.call(F_SETORIGIN, &[ent(bb), env.field_vector(me, ORIGIN)?])?;
        let angles = env.field_vector(me, ANGLES)?;
        env.set_field_vec(bb, ANGLES, angles.map(f32::from_bits))?;
        for k in [EFFECTS, HEALTH, ARMORVALUE] {
            env.set_field(bb, k, env.field(me, k)?)?;
        }
        env.call(F_SETSIZE, &[ent(bb), env.field_vector(me, MINS)?, env.field_vector(me, MAXS)?])?;
    }
    if env.global_true(G_INTERMISSION) {
        return done;
    }
    let mut keys = 0.0;
    env.set_field_float(me, PRESSEDKEYS, keys)?;
    let (x, y) = (env.field_float(me, MOVEMENT)?, env.field_float(me, MOVEMENT_Y)?);
    if x > 0.0 {
        keys = bitor(keys, 1);
    } else if x < 0.0 {
        keys = bitor(keys, 2);
    }
    if y > 0.0 {
        keys = bitor(keys, 8);
    } else if y < 0.0 {
        keys = bitor(keys, 4);
    }
    for (button, key) in BUTTONS {
        if env.field_true(me, button)? {
            keys = bitor(keys, key);
        }
    }
    env.set_field_float(me, PRESSEDKEYS, keys)?;
    done
}

/// `player_info_customize` (`server/player/info.qc`): whether viewer
/// `other` gets a player's info entity (its name over the head): not
/// for a player really dead or not playing, nor for itself or its
/// spectators; a teammate's always, bright (`VM_EF_FULLBRIGHT`); an
/// enemy's only with `g_showenemynames`, not when its body is the one
/// shown (`enemy`) and the viewer barely sees it (`player_alpha` below
/// 0.25), bright when seen through walls
/// (`plugin_chain_PlayerVisibleThroughWallFor`). Switched by
/// `sv_rust_customize`.
pub(super) const PLAYER_INFO_CUSTOMIZE: Rule = Rule {
    function: "player_info_customize",
    cvar: "sv_rust_customize",
    code: 0x43fc2b2558b22ada,
    parms: &[],
    returns: 1,
    fields: &["owner", "deadflag", "classname", "clientcamera", "team", "effects", "body", "enemy"],
    globals: &["self", "other", "DEAD_RESPAWNING", "team_teams", "g_showenemynames"],
    calls: &["player_alpha", "plugin_chain_PlayerVisibleThroughWallFor"],
    strings: &[],
    run: RuleRun::Acts(player_info_customize),
};

/// `float(void)`.
fn player_info_customize(env: &mut RuleEnv, _: &[[u32; 3]]) -> anyhow::Result<Option<[u32; 3]>> {
    const OWNER: usize = 0;
    const DEADFLAG: usize = 1;
    const CLASSNAME: usize = 2;
    const CLIENTCAMERA: usize = 3;
    const TEAM: usize = 4;
    const EFFECTS: usize = 5;
    const BODY: usize = 6;
    const ENEMY: usize = 7;
    const G_SELF: usize = 0;
    const G_OTHER: usize = 1;
    const G_DEAD_RESPAWNING: usize = 2;
    const G_TEAM_TEAMS: usize = 3;
    const G_SHOWENEMYNAMES: usize = 4;
    const F_ALPHA: usize = 0;
    const F_THROUGH_WALL: usize = 1;
    /// `VM_EF_FULLBRIGHT`.
    const FULLBRIGHT: i32 = 512;
    let (me, other) = (env.global(G_SELF), env.global(G_OTHER));
    let o = env.field(me, OWNER)?;
    let deadflag = env.field_float(o, DEADFLAG)?;
    if deadflag > 0.0 && deadflag <= env.global_float(G_DEAD_RESPAWNING) {
        return Ok(float(0.0));
    }
    if !env.field_is(o, CLASSNAME, b"player")? {
        return Ok(float(0.0));
    }
    if env.field(other, CLIENTCAMERA)? == o {
        return Ok(float(0.0));
    }
    let teams = env.global_float(G_TEAM_TEAMS);
    if teams != 0.0 && env.field_float(o, TEAM)? == env.field_float(other, TEAM)? {
        let effects = bitor(env.field_float(me, EFFECTS)?, FULLBRIGHT);
        env.set_field_float(me, EFFECTS, effects)?;
        return Ok(float(1.0));
    }
    if !env.global_true(G_SHOWENEMYNAMES) {
        return Ok(float(0.0));
    }
    if env.field(env.field(o, BODY)?, BODY)? == env.field(me, ENEMY)? && f32::from_bits(env.call(F_ALPHA, &[ent(o), ent(other)])?[0]) < 0.25 {
        return Ok(float(0.0));
    }
    let through = Vm::truth(env.call(F_THROUGH_WALL, &[ent(o), ent(other)])?[0]);
    let me = env.global(G_SELF);
    let effects = env.field_float(me, EFFECTS)?;
    env.set_field_float(me, EFFECTS, if through { bitor(effects, FULLBRIGHT) } else { bitand(effects, !FULLBRIGHT) })?;
    Ok(float(1.0))
}

/// `player_body_base_customize` (`server/player/body.qc`): a player's
/// body as viewer `other` sees it: as visible as `player_alpha` says
/// (none below 0), never to the player itself, drawn as the exterior
/// model to its spectators (`exteriormodeltoclient`), over walls
/// (`VM_EF_NODEPTHTEST`) when seen through them. Switched by
/// `sv_rust_customize`.
pub(super) const PLAYER_BODY_BASE_CUSTOMIZE: Rule = Rule {
    function: "player_body_base_customize",
    cvar: "sv_rust_customize",
    code: 0xaf6c7060664cf6c3,
    parms: &[],
    returns: 1,
    fields: &["alpha", "owner", "clientcamera", "exteriormodeltoclient", "effects"],
    globals: &["self", "other"],
    calls: &["player_alpha", "plugin_chain_PlayerVisibleThroughWallFor"],
    strings: &[],
    run: RuleRun::Acts(player_body_base_customize),
};

/// `float(void)`.
fn player_body_base_customize(env: &mut RuleEnv, _: &[[u32; 3]]) -> anyhow::Result<Option<[u32; 3]>> {
    const ALPHA: usize = 0;
    const OWNER: usize = 1;
    const CLIENTCAMERA: usize = 2;
    const EXTERIORMODELTOCLIENT: usize = 3;
    const EFFECTS: usize = 4;
    const G_SELF: usize = 0;
    const G_OTHER: usize = 1;
    const F_ALPHA: usize = 0;
    const F_THROUGH_WALL: usize = 1;
    /// `VM_EF_NODEPTHTEST`.
    const NODEPTHTEST: i32 = 8192;
    let me = env.global(G_SELF);
    let a = env.call(F_ALPHA, &[ent(env.field(me, OWNER)?), ent(env.global(G_OTHER))])?[0];
    env.set_field(me, ALPHA, a)?;
    let me = env.global(G_SELF);
    let other = env.global(G_OTHER);
    if env.field_float(me, ALPHA)? < 0.0 || env.field(me, OWNER)? == other {
        return Ok(float(0.0));
    }
    let owner = env.field(me, OWNER)?;
    let shown = if env.field(other, CLIENTCAMERA)? == owner && other != owner { other } else { 0 };
    env.set_field(me, EXTERIORMODELTOCLIENT, shown)?;
    let through = Vm::truth(env.call(F_THROUGH_WALL, &[ent(env.field(me, OWNER)?), ent(env.global(G_OTHER))])?[0]);
    let me = env.global(G_SELF);
    let effects = env.field_float(me, EFFECTS)?;
    env.set_field_float(me, EFFECTS, if through { bitor(effects, NODEPTHTEST) } else { bitand(effects, !NODEPTHTEST) })?;
    Ok(float(1.0))
}

/// `player_body_torso_customize` (`server/player/body.qc`): a body's
/// torso as viewer `other` sees it: as visible as `player_alpha` says
/// (none below 0), over walls (`VM_EF_NODEPTHTEST`) when seen through
/// them. Switched by `sv_rust_customize`.
pub(super) const PLAYER_BODY_TORSO_CUSTOMIZE: Rule = Rule {
    function: "player_body_torso_customize",
    cvar: "sv_rust_customize",
    code: 0x074b38f518d21a9b,
    parms: &[],
    returns: 1,
    fields: &["alpha", "owner", "effects"],
    globals: &["self", "other"],
    calls: &["player_alpha", "plugin_chain_PlayerVisibleThroughWallFor"],
    strings: &[],
    run: RuleRun::Acts(player_body_torso_customize),
};

/// `float(void)`.
fn player_body_torso_customize(env: &mut RuleEnv, _: &[[u32; 3]]) -> anyhow::Result<Option<[u32; 3]>> {
    const ALPHA: usize = 0;
    const OWNER: usize = 1;
    const EFFECTS: usize = 2;
    const G_SELF: usize = 0;
    const G_OTHER: usize = 1;
    const F_ALPHA: usize = 0;
    const F_THROUGH_WALL: usize = 1;
    /// `VM_EF_NODEPTHTEST`.
    const NODEPTHTEST: i32 = 8192;
    let me = env.global(G_SELF);
    let o = env.field(me, OWNER)?;
    let a = env.call(F_ALPHA, &[ent(o), ent(env.global(G_OTHER))])?[0];
    env.set_field(me, ALPHA, a)?;
    if env.field_float(env.global(G_SELF), ALPHA)? < 0.0 {
        return Ok(float(0.0));
    }
    let through = Vm::truth(env.call(F_THROUGH_WALL, &[ent(o), ent(env.global(G_OTHER))])?[0]);
    let me = env.global(G_SELF);
    let effects = env.field_float(me, EFFECTS)?;
    env.set_field_float(me, EFFECTS, if through { bitor(effects, NODEPTHTEST) } else { bitand(effects, !NODEPTHTEST) })?;
    Ok(float(1.0))
}

/// `weapon_model_customize` (`server/weapon/model.qc`): a first-person
/// gun is drawn for its player (the akimbo ghost's owner), or for viewer
/// `other` when it spectates that player; hidden from everyone while
/// that player itself spectates someone. Switched by
/// `sv_rust_customize`.
pub(super) const WEAPON_MODEL_CUSTOMIZE: Rule = Rule {
    function: "weapon_model_customize",
    cvar: "sv_rust_customize",
    code: 0x39facd49dfb9a7f1,
    parms: &[],
    returns: 1,
    fields: &["viewmodelforclient", "owner", "clientcamera"],
    globals: &["self", "other"],
    calls: &["akimbo_owner"],
    strings: &[],
    run: RuleRun::Acts(weapon_model_customize),
};

/// `float(void)`.
fn weapon_model_customize(env: &mut RuleEnv, _: &[[u32; 3]]) -> anyhow::Result<Option<[u32; 3]>> {
    const VIEWMODELFORCLIENT: usize = 0;
    const OWNER: usize = 1;
    const CLIENTCAMERA: usize = 2;
    const G_SELF: usize = 0;
    const G_OTHER: usize = 1;
    const F_AKIMBO_OWNER: usize = 0;
    let me = env.global(G_SELF);
    let v = env.call(F_AKIMBO_OWNER, &[ent(env.field(me, OWNER)?)])?[0];
    env.set_field(me, VIEWMODELFORCLIENT, v)?;
    let (me, other) = (env.global(G_SELF), env.global(G_OTHER));
    let v = env.field(me, VIEWMODELFORCLIENT)?;
    if env.field(other, CLIENTCAMERA)? == v && other != v {
        env.set_field(me, VIEWMODELFORCLIENT, other)?;
        return Ok(float(1.0));
    }
    if env.field(v, CLIENTCAMERA)? != v {
        return Ok(float(0.0));
    }
    Ok(float(1.0))
}

/// `player_body_customize` (`server/player/body.qc`): a player's
/// visible model as viewer `other` sees it: as visible as `player_alpha`
/// says (none below 0), attached to the player itself for its own view
/// and to its body for the others (when attached), over walls
/// (`VM_EF_NODEPTHTEST`) when seen through them, its guns as visible as
/// it, and its level of detail chosen by the viewer's
/// `cl_playerdetailreduction` (-2 or below the lowest, -1 the middle, 0
/// or below the highest; above 0, the distance plus 100 times it, past
/// `sv_loddistance2` the lowest, past `sv_loddistance1` the middle).
/// Switched by `sv_rust_customize`.
pub(super) const PLAYER_BODY_CUSTOMIZE: Rule = Rule {
    function: "player_body_customize",
    cvar: "sv_rust_customize",
    code: 0x10cf1a7d02467ed0,
    parms: &[],
    returns: 1,
    fields: &[
        "owner",
        "alpha",
        "tag_entity",
        "body",
        "effects",
        "weaponentity",
        "exteriorweaponentity",
        "cvar_cl_playerdetailreduction",
        "modelindex",
        "modelindex_lod0",
        "modelindex_lod1",
        "modelindex_lod2",
        "origin",
    ],
    globals: &["self", "other", "sv_loddistance1", "sv_loddistance2"],
    calls: &["player_alpha", "plugin_chain_PlayerVisibleThroughWallFor", "vlen"],
    strings: &[],
    run: RuleRun::Acts(player_body_customize),
};

/// `float(void)`.
fn player_body_customize(env: &mut RuleEnv, _: &[[u32; 3]]) -> anyhow::Result<Option<[u32; 3]>> {
    const OWNER: usize = 0;
    const ALPHA: usize = 1;
    const TAG_ENTITY: usize = 2;
    const BODY: usize = 3;
    const EFFECTS: usize = 4;
    const WEAPONENTITY: usize = 5;
    const EXTERIORWEAPONENTITY: usize = 6;
    const REDUCTION: usize = 7;
    const MODELINDEX: usize = 8;
    const LOD0: usize = 9;
    const LOD1: usize = 10;
    const LOD2: usize = 11;
    const ORIGIN: usize = 12;
    const G_SELF: usize = 0;
    const G_OTHER: usize = 1;
    const G_LODDISTANCE1: usize = 2;
    const G_LODDISTANCE2: usize = 3;
    const F_ALPHA: usize = 0;
    const F_THROUGH_WALL: usize = 1;
    const F_VLEN: usize = 2;
    /// `VM_EF_NODEPTHTEST`.
    const NODEPTHTEST: i32 = 8192;
    let me = env.global(G_SELF);
    let o = env.field(me, OWNER)?;
    let a = env.call(F_ALPHA, &[ent(o), ent(env.global(G_OTHER))])?[0];
    env.set_field(me, ALPHA, a)?;
    let me = env.global(G_SELF);
    if env.field_float(me, ALPHA)? < 0.0 {
        return Ok(float(0.0));
    }
    if Vm::truth(env.field(me, TAG_ENTITY)?) {
        let other = env.global(G_OTHER);
        let to = if other == env.field(me, OWNER)? { other } else { env.field(me, BODY)? };
        env.set_field(me, TAG_ENTITY, to)?;
    }
    let through = Vm::truth(env.call(F_THROUGH_WALL, &[ent(o), ent(env.global(G_OTHER))])?[0]);
    let me = env.global(G_SELF);
    let effects = env.field_float(me, EFFECTS)?;
    env.set_field_float(me, EFFECTS, if through { bitor(effects, NODEPTHTEST) } else { bitand(effects, !NODEPTHTEST) })?;
    let weapon = env.field(me, WEAPONENTITY)?;
    if Vm::truth(weapon) {
        let a = env.field(me, ALPHA)?;
        env.set_field(weapon, ALPHA, a)?;
        let exterior = env.field(me, EXTERIORWEAPONENTITY)?;
        if Vm::truth(exterior) {
            let a = env.field(me, ALPHA)?;
            env.set_field(exterior, ALPHA, a)?;
        }
    }
    let other = env.global(G_OTHER);
    let reduction = env.field_float(other, REDUCTION)?;
    let lod = if reduction <= 0.0 {
        if reduction <= -2.0 {
            LOD2
        } else if reduction <= -1.0 {
            LOD1
        } else {
            LOD0
        }
    } else {
        let d = sub(env.field_vec(o, ORIGIN)?, env.field_vec(other, ORIGIN)?);
        let len = f32::from_bits(env.call(F_VLEN, &[vec3(d)])?[0]);
        let far = (len + 100.0) * env.field_float(env.global(G_OTHER), REDUCTION)?;
        if far > env.global_float(G_LODDISTANCE2) {
            LOD2
        } else if far > env.global_float(G_LODDISTANCE1) {
            LOD1
        } else {
            LOD0
        }
    };
    let me = env.global(G_SELF);
    let index = env.field(me, lod)?;
    env.set_field(me, MODELINDEX, index)?;
    Ok(float(1.0))
}

/// `player_info_spec_customize` (`server/player/info.qc`): the info
/// entity's part for spectators goes, for a playing player, to the
/// viewers that spectate it and asked to see who spectates
/// (`CLIENT_FLAG_RM_SHOWSPEC` in `client_flags`). Switched by
/// `sv_rust_customize`.
pub(super) const PLAYER_INFO_SPEC_CUSTOMIZE: Rule = Rule {
    function: "player_info_spec_customize",
    cvar: "sv_rust_customize",
    code: 0x13a0436f5f88c6fb,
    parms: &[],
    returns: 1,
    fields: &["owner", "classname", "client_flags", "clientcamera"],
    globals: &["self", "other"],
    calls: &[],
    strings: &[],
    run: RuleRun::Acts(player_info_spec_customize),
};

/// `float(void)`.
fn player_info_spec_customize(env: &mut RuleEnv, _: &[[u32; 3]]) -> anyhow::Result<Option<[u32; 3]>> {
    const OWNER: usize = 0;
    const CLASSNAME: usize = 1;
    const CLIENT_FLAGS: usize = 2;
    const CLIENTCAMERA: usize = 3;
    const G_SELF: usize = 0;
    const G_OTHER: usize = 1;
    /// `CLIENT_FLAG_RM_SHOWSPEC`.
    const SHOWSPEC: i32 = 128;
    let (me, other) = (env.global(G_SELF), env.global(G_OTHER));
    let o = env.field(me, OWNER)?;
    if !env.field_is(o, CLASSNAME, b"player")? {
        return Ok(float(0.0));
    }
    let shown = bitand(env.field_float(other, CLIENT_FLAGS)?, SHOWSPEC) != 0.0 && env.field(other, CLIENTCAMERA)? == o;
    Ok(float(if shown { 1.0 } else { 0.0 }))
}

/// `weapon_model_exterior_customize` (`server/weapon/model.qc`): a gun
/// in a player's hands as viewer `other` sees it: as visible as
/// `player_alpha` says, not at all at 0 or below. Switched by
/// `sv_rust_customize`.
pub(super) const WEAPON_MODEL_EXTERIOR_CUSTOMIZE: Rule = Rule {
    function: "weapon_model_exterior_customize",
    cvar: "sv_rust_customize",
    code: 0x1e0a38986852c00a,
    parms: &[],
    returns: 1,
    fields: &["alpha", "owner"],
    globals: &["self", "other"],
    calls: &["player_alpha"],
    strings: &[],
    run: RuleRun::Acts(weapon_model_exterior_customize),
};

/// `float(void)`.
fn weapon_model_exterior_customize(env: &mut RuleEnv, _: &[[u32; 3]]) -> anyhow::Result<Option<[u32; 3]>> {
    const ALPHA: usize = 0;
    const OWNER: usize = 1;
    const G_SELF: usize = 0;
    const G_OTHER: usize = 1;
    const F_ALPHA: usize = 0;
    let me = env.global(G_SELF);
    let a = env.call(F_ALPHA, &[ent(env.field(me, OWNER)?), ent(env.global(G_OTHER))])?[0];
    env.set_field(me, ALPHA, a)?;
    let shown = env.field_float(env.global(G_SELF), ALPHA)? > 0.0;
    Ok(float(if shown { 1.0 } else { 0.0 }))
}

/// `player_info_think` (`server/player/info.qc`): each frame, a
/// player's info entity (sent to the clients for their radar and team
/// overlays) follows its player (`player_entity` of its owner, the body
/// of its body when it has one): which entity it shows (`SendFlags` 1),
/// its x and y (2), its height and yaw (4), its top (`maxs_z` as
/// `view_ofs_z`, 8), its health and armour (16, sent when either
/// differs from the info's, rounded down). Switched by
/// `sv_rust_player_info`.
pub(super) const PLAYER_INFO_THINK: Rule = Rule {
    function: "player_info_think",
    cvar: "sv_rust_player_info",
    code: 0x0d192f4e965f1a3c,
    parms: &[],
    returns: 0,
    fields: &[
        "nextthink", "owner", "body", "enemy", "SendFlags", "origin", "origin_x", "origin_y", "origin_z", "angles_y", "maxs_z", "view_ofs_z", "health", "armorvalue",
    ],
    globals: &["self", "time"],
    calls: &["player_entity"],
    strings: &[],
    run: RuleRun::Acts(player_info_think),
};

/// `void(void)`.
fn player_info_think(env: &mut RuleEnv, _: &[[u32; 3]]) -> anyhow::Result<Option<[u32; 3]>> {
    const NEXTTHINK: usize = 0;
    const OWNER: usize = 1;
    const BODY: usize = 2;
    const ENEMY: usize = 3;
    const SENDFLAGS: usize = 4;
    const ORIGIN: usize = 5;
    const ORIGIN_X: usize = 6;
    const ORIGIN_Y: usize = 7;
    const ORIGIN_Z: usize = 8;
    const ANGLES_Y: usize = 9;
    const MAXS_Z: usize = 10;
    const VIEW_OFS_Z: usize = 11;
    const HEALTH: usize = 12;
    const ARMORVALUE: usize = 13;
    const G_SELF: usize = 0;
    const G_TIME: usize = 1;
    const F_PLAYER_ENTITY: usize = 0;
    let me = env.global(G_SELF);
    env.set_field(me, NEXTTHINK, env.global(G_TIME))?;
    let mut o = env.call(F_PLAYER_ENTITY, &[ent(env.field(me, OWNER)?)])?[0];
    if Vm::truth(env.field(o, BODY)?) {
        o = env.field(env.field(o, BODY)?, BODY)?;
    }
    let send = |env: &mut RuleEnv, bit: i32| -> anyhow::Result<()> {
        let flags = bitor(env.field_float(me, SENDFLAGS)?, bit);
        env.set_field_float(me, SENDFLAGS, flags)
    };
    if env.field(me, ENEMY)? != o {
        env.set_field(me, ENEMY, o)?;
        send(env, 1)?;
    }
    // The owner's origin as it is now, its bits.
    let v = env.field_vector(o, ORIGIN)?;
    let f = f32::from_bits;
    if f(v[0]) != env.field_float(me, ORIGIN_X)? || f(v[1]) != env.field_float(me, ORIGIN_Y)? {
        env.set_field(me, ORIGIN_X, v[0])?;
        env.set_field(me, ORIGIN_Y, v[1])?;
        send(env, 2)?;
    }
    if f(v[2]) != env.field_float(me, ORIGIN_Z)? || env.field_float(o, ANGLES_Y)? != env.field_float(me, ANGLES_Y)? {
        env.set_field(me, ANGLES_Y, env.field(o, ANGLES_Y)?)?;
        env.set_field(me, ORIGIN_Z, v[2])?;
        send(env, 4)?;
    }
    if env.field_float(o, MAXS_Z)? != env.field_float(me, VIEW_OFS_Z)? {
        env.set_field(me, VIEW_OFS_Z, env.field(o, MAXS_Z)?)?;
        send(env, 8)?;
    }
    if env.field_float(o, HEALTH)? != env.field_float(me, HEALTH)?.floor() || env.field_float(o, ARMORVALUE)? != env.field_float(me, ARMORVALUE)?.floor() {
        env.set_field(me, HEALTH, env.field(o, HEALTH)?)?;
        env.set_field(me, ARMORVALUE, env.field(o, ARMORVALUE)?)?;
        send(env, 16)?;
    }
    Ok(Some([env.vm.globals[0]; 3]))
}

/// `chat_bubble_think` (`server/chat.qc`): each frame, the bubble shown
/// over a player typing (`BUTTON_CHAT`) is removed once its player left
/// (another `playerid`) or changed bodies; above the player's head
/// (15 units over its `maxs_z`) while it types as a player, hidden
/// (`VM_EF_NODRAW`) otherwise. Switched by `sv_rust_chat_bubble`.
pub(super) const CHAT_BUBBLE_THINK: Rule = Rule {
    function: "chat_bubble_think",
    cvar: "sv_rust_chat_bubble",
    code: 0x3fd80d6a20c2ea32,
    parms: &[],
    returns: 0,
    fields: &["owner", "playerid", "body", "tag_entity", "buttonchat", "classname", "maxs_z", "effects", "nextthink"],
    globals: &["self", "time"],
    calls: &["remove", "setorigin"],
    strings: &[],
    run: RuleRun::Acts(chat_bubble_think),
};

/// `void(void)`.
fn chat_bubble_think(env: &mut RuleEnv, _: &[[u32; 3]]) -> anyhow::Result<Option<[u32; 3]>> {
    const OWNER: usize = 0;
    const PLAYERID: usize = 1;
    const BODY: usize = 2;
    const TAG_ENTITY: usize = 3;
    const BUTTONCHAT: usize = 4;
    const CLASSNAME: usize = 5;
    const MAXS_Z: usize = 6;
    const EFFECTS: usize = 7;
    const NEXTTHINK: usize = 8;
    const G_SELF: usize = 0;
    const G_TIME: usize = 1;
    const F_REMOVE: usize = 0;
    const F_SETORIGIN: usize = 1;
    /// `VM_EF_NODRAW`.
    const NODRAW: i32 = 16;
    let done = Ok(Some([env.vm.globals[0]; 3]));
    let me = env.global(G_SELF);
    let o = env.field(me, OWNER)?;
    if env.field_float(o, PLAYERID)? != env.field_float(me, PLAYERID)? || env.field(o, BODY)? != env.field(me, TAG_ENTITY)? {
        env.call(F_REMOVE, &[ent(me)])?;
        return done;
    }
    if env.field_float(o, BUTTONCHAT)? != 0.0 && env.field_is(o, CLASSNAME, b"player")? {
        // `'0 0 15' + o.maxs_z * '0 0 1'`, as computed.
        let m = env.field_float(o, MAXS_Z)?;
        env.call(F_SETORIGIN, &[ent(me), vec3([0.0 + m * 0.0, 0.0 + m * 0.0, 15.0 + m * 1.0])])?;
        let effects = env.field_float(me, EFFECTS)?;
        if bitand(effects, NODRAW) != 0.0 {
            env.set_field_float(me, EFFECTS, bitand(effects, !NODRAW))?;
        }
    } else {
        let effects = env.field_float(me, EFFECTS)?;
        if bitand(effects, NODRAW) == 0.0 {
            env.set_field_float(me, EFFECTS, bitor(effects, NODRAW))?;
        }
    }
    env.set_field(me, NEXTTHINK, env.global(G_TIME))?;
    done
}

/// `fire_is_burning` (`server/fire.qc`): 1 while `e` burns (`time`
/// before its `fire_endtime`), else 0. Switched by
/// `sv_rust_fire_effect`.
pub(super) const FIRE_IS_BURNING: Rule = Rule {
    function: "fire_is_burning",
    cvar: "sv_rust_fire_effect",
    code: 0x65ac21ad6f13767a,
    parms: &[1],
    returns: 1,
    fields: &["fire_endtime"],
    globals: &["time"],
    calls: &[],
    strings: &[],
    run: RuleRun::Acts(fire_is_burning),
};

/// `float(entity e)`.
fn fire_is_burning(env: &mut RuleEnv, args: &[[u32; 3]]) -> anyhow::Result<Option<[u32; 3]>> {
    const FIRE_ENDTIME: usize = 0;
    const G_TIME: usize = 0;
    let burning = env.global_float(G_TIME) < env.field_float(args[0][0], FIRE_ENDTIME)?;
    Ok(float(if burning { 1.0 } else { 0.0 }))
}

/// `fire_apply_effect` (`server/fire.qc`): flames on `e`
/// (`VM_EF_FLAME`) while it burns, none after. Switched by
/// `sv_rust_fire_effect`.
pub(super) const FIRE_APPLY_EFFECT: Rule = Rule {
    function: "fire_apply_effect",
    cvar: "sv_rust_fire_effect",
    code: 0xaec7cc05ae9cd545,
    parms: &[1],
    returns: 0,
    fields: &["effects"],
    globals: &[],
    calls: &["fire_is_burning"],
    strings: &[],
    run: RuleRun::Acts(fire_apply_effect),
};

/// `void(entity e)`.
fn fire_apply_effect(env: &mut RuleEnv, args: &[[u32; 3]]) -> anyhow::Result<Option<[u32; 3]>> {
    const EFFECTS: usize = 0;
    const F_IS_BURNING: usize = 0;
    /// `VM_EF_FLAME`.
    const FLAME: i32 = 1024;
    let e = args[0][0];
    let burning = Vm::truth(env.call(F_IS_BURNING, &[ent(e)])?[0]);
    let effects = env.field_float(e, EFFECTS)?;
    env.set_field_float(e, EFFECTS, if burning { bitor(effects, FLAME) } else { bitand(effects, !FLAME) })?;
    Ok(Some([env.vm.globals[0]; 3]))
}

/// `weapon_melee_player_think` (`server/weapon/melee.qc`): after the
/// player's think this hooks (`weapon_melee_player_think_next`), a melee
/// attack is tried with the hook button (`g_balance_melee_button_hook`)
/// or the use button (`g_balance_melee_button_use`) when one is allowed
/// now (`weapon_melee_possible(FALSE)`). Switched by
/// `sv_rust_melee_think`.
pub(super) const WEAPON_MELEE_PLAYER_THINK: Rule = Rule {
    function: "weapon_melee_player_think",
    cvar: "sv_rust_melee_think",
    code: 0xe3a90d3071516be3,
    parms: &[],
    returns: 0,
    fields: &["button6", "buttonuse"],
    globals: &["self", "weapon_melee_player_think_next", "g_balance_melee_button_hook", "g_balance_melee_button_use"],
    calls: &["weapon_melee_possible", "weapon_melee_attack_check"],
    strings: &[],
    run: RuleRun::Acts(weapon_melee_player_think),
};

/// `void(void)`.
fn weapon_melee_player_think(env: &mut RuleEnv, _: &[[u32; 3]]) -> anyhow::Result<Option<[u32; 3]>> {
    const BUTTON_HOOK: usize = 0;
    const BUTTON_USE: usize = 1;
    const G_SELF: usize = 0;
    const G_NEXT: usize = 1;
    const G_BUTTON_HOOK: usize = 2;
    const G_BUTTON_USE: usize = 3;
    const F_POSSIBLE: usize = 0;
    const F_ATTACK_CHECK: usize = 1;
    env.call_function(env.global(G_NEXT) as usize, &[])?;
    let me = env.global(G_SELF);
    // `&&` and `||` on floats: true when not 0 (a NaN too).
    let pressed = (env.global_float(G_BUTTON_HOOK) != 0.0 && env.field_float(me, BUTTON_HOOK)? != 0.0)
        || (env.global_float(G_BUTTON_USE) != 0.0 && env.field_float(me, BUTTON_USE)? != 0.0);
    if pressed && Vm::truth(env.call(F_POSSIBLE, &[arg(0.0)])?[0]) {
        env.call(F_ATTACK_CHECK, &[])?;
    }
    Ok(Some([env.vm.globals[0]; 3]))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_fade_constant_is_fteqccs() {
        assert_eq!(INV_330.to_bits(), 0x3b46980c);
    }
}

/// `FL_CLIENT`: an entity a client plays.
const FL_CLIENT_FLAG: i32 = 8;

/// `for (cl = world; (cl = nextent(cl)) && num_for_edict(cl) <=
/// client_max_count; )` with `FL_CLIENT` (`CLIENT_FOR_EACH`): the next
/// client after `e`, 0 at the end. `flags` is the rule's field key,
/// `nextent` and `vm_num_for_edict` its calls, `client_max_count` its
/// global.
fn next_client(env: &mut RuleEnv, mut e: u32, flags: usize, (f_nextent, f_num): (usize, usize), g_max: usize) -> anyhow::Result<u32> {
    loop {
        e = env.call(f_nextent, &[ent(e)])?[0];
        // `!(a <= b)` keeps the QuakeC's end on a NaN count.
        if !Vm::truth(e) || !(f32::from_bits(env.call(f_num, &[ent(e)])?[0]) <= env.global_float(g_max)) {
            return Ok(0);
        }
        if bitand(env.field_float(e, flags)?, FL_CLIENT_FLAG) != 0.0 {
            return Ok(e);
        }
    }
}

/// `client_view_angles_set` (`server/client.qc`): client `cl` looks at
/// angles `a` (`v_angle`), and each real client seeing through it
/// (itself, or a spectator whose `clientcamera` it is) is told so
/// (`SVC_SETANGLE`, three angles). Switched by `sv_rust_spectator_camera`.
pub(super) const CLIENT_VIEW_ANGLES_SET: Rule = Rule {
    function: "client_view_angles_set",
    cvar: "sv_rust_spectator_camera",
    code: 0x8b3554cfad029c52,
    parms: &[1, 3],
    returns: 0,
    fields: &["v_angle", "flags", "clientcamera"],
    globals: &["client_max_count", "msg_entity"],
    calls: &["nextent", "vm_num_for_edict", "clienttype", "vm_WriteByte", "vm_WriteAngle"],
    strings: &[],
    run: RuleRun::Acts(client_view_angles_set),
};

/// `void(entity cl, vector a)`.
fn client_view_angles_set(env: &mut RuleEnv, args: &[[u32; 3]]) -> anyhow::Result<Option<[u32; 3]>> {
    const V_ANGLE: usize = 0;
    const FLAGS: usize = 1;
    const CLIENTCAMERA: usize = 2;
    const G_MAX: usize = 0;
    const G_MSG_ENTITY: usize = 1;
    const F_NEXTENT: usize = 0;
    const F_NUM: usize = 1;
    const F_CLIENTTYPE: usize = 2;
    const F_WRITEBYTE: usize = 3;
    const F_WRITEANGLE: usize = 4;
    /// `MSG_ONE`, `SVC_SETANGLE`, `CLIENTTYPE_REAL`, folded constants.
    const MSG_ONE: f32 = 1.0;
    const SVC_SETANGLE: f32 = 10.0;
    const CLIENTTYPE_REAL: f32 = 1.0;
    let (cl, a) = (args[0][0], args[1]);
    env.set_field_vec(cl, V_ANGLE, a.map(f32::from_bits))?;
    let mut e = 0;
    loop {
        e = next_client(env, e, FLAGS, (F_NEXTENT, F_NUM), G_MAX)?;
        if e == 0 {
            break;
        }
        if f32::from_bits(env.call(F_CLIENTTYPE, &[ent(e)])?[0]) != CLIENTTYPE_REAL || env.field(e, CLIENTCAMERA)? != cl {
            continue;
        }
        env.set_global(G_MSG_ENTITY, e);
        env.call(F_WRITEBYTE, &[arg(MSG_ONE), arg(SVC_SETANGLE)])?;
        for angle in a {
            env.call(F_WRITEANGLE, &[arg(MSG_ONE), [angle, 0, 0]])?;
        }
    }
    Ok(Some([env.vm.globals[0]; 3]))
}

/// `spectator_camera_adjust` (`server/spectator.qc`): `adjust_func`
/// becomes the camera picker (`spectator_camera_adjust_func`); each
/// client looks through the camera it picks for it (for a spectator,
/// for the one it watches), when it picks one. Switched by
/// `sv_rust_spectator_camera`.
pub(super) const SPECTATOR_CAMERA_ADJUST: Rule = Rule {
    function: "spectator_camera_adjust",
    cvar: "sv_rust_spectator_camera",
    code: 0xcbc50fec9b196096,
    parms: &[1],
    returns: 0,
    fields: &["flags", "classname", "clientcamera", "clientdataent"],
    globals: &["spectator_camera_adjust_func", "client_max_count"],
    calls: &["nextent", "vm_num_for_edict"],
    strings: &["spectator"],
    run: RuleRun::Acts(spectator_camera_adjust),
};

/// `void(entity(entity e) adjust_func)`.
fn spectator_camera_adjust(env: &mut RuleEnv, args: &[[u32; 3]]) -> anyhow::Result<Option<[u32; 3]>> {
    const FLAGS: usize = 0;
    const CLASSNAME: usize = 1;
    const CLIENTCAMERA: usize = 2;
    const CLIENTDATAENT: usize = 3;
    const G_ADJUST: usize = 0;
    const G_MAX: usize = 1;
    const F_NEXTENT: usize = 0;
    const F_NUM: usize = 1;
    let adjust = args[0][0];
    env.set_global(G_ADJUST, adjust);
    let mut cl = 0;
    loop {
        cl = next_client(env, cl, FLAGS, (F_NEXTENT, F_NUM), G_MAX)?;
        if cl == 0 {
            break;
        }
        let of = if env.field_is(cl, CLASSNAME, b"spectator")? { env.field(cl, CLIENTCAMERA)? } else { cl };
        let camera = env.call_function(adjust as usize, &[ent(of)])?[0];
        if Vm::truth(camera) {
            env.set_field(cl, CLIENTDATAENT, camera)?;
            env.set_field(cl, CLIENTCAMERA, camera)?;
        }
    }
    Ok(Some([env.vm.globals[0]; 3]))
}

/// `spectator_camera_unadjust` (`server/spectator.qc`): the camera
/// picker `adjust_func` is dropped when it is the current one; each
/// client looking through `camera` looks again through its own eyes (a
/// spectator through the player it watches, its `enemy`). Switched by
/// `sv_rust_spectator_camera`.
pub(super) const SPECTATOR_CAMERA_UNADJUST: Rule = Rule {
    function: "spectator_camera_unadjust",
    cvar: "sv_rust_spectator_camera",
    code: 0xc9f67b2ac8d3ba80,
    parms: &[1, 1],
    returns: 0,
    fields: &["flags", "clientcamera", "classname", "clientdataent", "enemy"],
    globals: &["spectator_camera_adjust_func", "client_max_count"],
    calls: &["nextent", "vm_num_for_edict"],
    strings: &["spectator"],
    run: RuleRun::Acts(spectator_camera_unadjust),
};

/// `void(entity(entity e) adjust_func, entity camera)`.
fn spectator_camera_unadjust(env: &mut RuleEnv, args: &[[u32; 3]]) -> anyhow::Result<Option<[u32; 3]>> {
    const FLAGS: usize = 0;
    const CLIENTCAMERA: usize = 1;
    const CLASSNAME: usize = 2;
    const CLIENTDATAENT: usize = 3;
    const ENEMY: usize = 4;
    const G_ADJUST: usize = 0;
    const G_MAX: usize = 1;
    const F_NEXTENT: usize = 0;
    const F_NUM: usize = 1;
    let (adjust, camera) = (args[0][0], args[1][0]);
    if env.global(G_ADJUST) == adjust {
        env.set_global(G_ADJUST, 0);
    }
    let mut cl = 0;
    loop {
        cl = next_client(env, cl, FLAGS, (F_NEXTENT, F_NUM), G_MAX)?;
        if cl == 0 {
            break;
        }
        if env.field(cl, CLIENTCAMERA)? != camera {
            continue;
        }
        let eyes = if env.field_is(cl, CLASSNAME, b"spectator")? { env.field(cl, ENEMY)? } else { cl };
        env.set_field(cl, CLIENTDATAENT, eyes)?;
        env.set_field(cl, CLIENTCAMERA, eyes)?;
    }
    Ok(Some([env.vm.globals[0]; 3]))
}

/// `player_clear` (`server/player.qc`): what a player leaves behind when
/// it dies (`killed`, its portals cleared later) or leaves the game: its
/// portals, each weapon's state for it (`weapon_action` with
/// `WEAPON_REQUEST_RESETPLAYER` then `WEAPON_REQUEST_CLEAR`, weapons
/// `WEAPON_FIRST` 1 to `WEAPON_LAST_EXTRA` 39, folded) and its time to
/// the next attack with each (the `attack_finished_for` field array, 0),
/// the chain's (`plugin_chain_player_clear`), its waypoints; a player
/// disconnecting loses its body and its model's name. `self` is read
/// again after each call, as the QuakeC does. Switched by
/// `sv_rust_player_clear`.
pub(super) const PLAYER_CLEAR: Rule = Rule {
    function: "player_clear",
    cvar: "sv_rust_player_clear",
    code: 0x80242f7143be340b,
    parms: &[1],
    returns: 0,
    fields: &["classname", "body", "playermodel"],
    globals: &["self", "plugin_chain_player_clear"],
    calls: &["portal_clear_all_later", "portal_clear_all", "weapon_action", "attack_finished_for##GETFP", "marker_PlayerDead", "str_unzone_ifneeded", "player_body_remove"],
    strings: &["disconnecting"],
    run: RuleRun::Acts(player_clear),
};

/// `void(float killed)`.
fn player_clear(env: &mut RuleEnv, args: &[[u32; 3]]) -> anyhow::Result<Option<[u32; 3]>> {
    const CLASSNAME: usize = 0;
    const BODY: usize = 1;
    const PLAYERMODEL: usize = 2;
    const G_SELF: usize = 0;
    const G_CHAIN: usize = 1;
    const F_CLEAR_LATER: usize = 0;
    const F_CLEAR: usize = 1;
    const F_WEAPON_ACTION: usize = 2;
    const F_FINISHED_FOR: usize = 3;
    const F_MARKER_DEAD: usize = 4;
    const F_UNZONE: usize = 5;
    const F_BODY_REMOVE: usize = 6;
    /// `WEAPON_FIRST`, `WEAPON_LAST_EXTRA`, `WEAPON_REQUEST_RESETPLAYER`,
    /// `WEAPON_REQUEST_CLEAR`.
    const FIRST: f32 = 1.0;
    const LAST: f32 = 39.0;
    const RESETPLAYER: f32 = 8.0;
    const CLEAR: f32 = 9.0;
    let killed = args[0];
    let portals = if Vm::truth(killed[0]) { F_CLEAR_LATER } else { F_CLEAR };
    env.call(portals, &[ent(env.global(G_SELF))])?;
    let mut j = FIRST;
    while j <= LAST {
        env.call(F_WEAPON_ACTION, &[arg(j), arg(RESETPLAYER)])?;
        env.call(F_WEAPON_ACTION, &[arg(j), arg(CLEAR)])?;
        let field = env.call(F_FINISHED_FOR, &[arg(j - FIRST)])?[0];
        env.set_field_by_ofs(env.global(G_SELF), field, 0)?;
        j += 1.0;
    }
    env.call_function(env.global(G_CHAIN) as usize, &[killed])?;
    env.call(F_MARKER_DEAD, &[])?;
    let me = env.global(G_SELF);
    if env.field_is(me, CLASSNAME, b"disconnecting")? {
        let model = env.field(env.field(me, BODY)?, PLAYERMODEL)?;
        env.call(F_UNZONE, &[[model, 0, 0]])?;
        env.call(F_BODY_REMOVE, &[])?;
    }
    Ok(Some([env.vm.globals[0]; 3]))
}

/// `player_can_fire` (`server/player.qc`): whether player `plr` may
/// fire weapon `wep`: not dead, not before the match starts (unless the
/// map restarts), then as the mode hooks say
/// (`plugin_chain_player_can_fire`). Switched by
/// `sv_rust_player_helpers`.
pub(super) const PLAYER_CAN_FIRE: Rule = Rule {
    function: "player_can_fire",
    cvar: "sv_rust_player_helpers",
    code: 0x30b9fa1d7c8472e3,
    parms: &[1, 1],
    returns: 1,
    fields: &["deadflag"],
    globals: &["time", "map_starttime", "map_restart_active", "plugin_chain_player_can_fire"],
    calls: &[],
    strings: &[],
    run: RuleRun::Acts(player_can_fire),
};

/// `float(entity plr, float wep)`.
fn player_can_fire(env: &mut RuleEnv, args: &[[u32; 3]]) -> anyhow::Result<Option<[u32; 3]>> {
    const DEADFLAG: usize = 0;
    const G_TIME: usize = 0;
    const G_START: usize = 1;
    const G_RESTART: usize = 2;
    const G_CHAIN: usize = 3;
    if env.field_true(args[0][0], DEADFLAG)? {
        return Ok(float(0.0));
    }
    if env.global_float(G_TIME) < env.global_float(G_START) && !env.global_true(G_RESTART) {
        return Ok(float(0.0));
    }
    let r = env.call_function(env.global(G_CHAIN) as usize, &[args[0], args[1]])?;
    Ok(Some([r[0], 0, 0]))
}

/// `player_calc_regen` (`server/player.qc`): `current` regenerated
/// toward `stable` (by `regenfactor` × `regenframetime` of the gap, at
/// most to it); snapped to it within 0.25 below; unchanged above it.
/// Switched by `sv_rust_player_helpers`.
pub(super) const PLAYER_CALC_REGEN: Rule = Rule {
    function: "player_calc_regen",
    cvar: "sv_rust_player_helpers",
    code: 0x52cd2210fbd8e505,
    parms: &[1, 1, 1, 1],
    returns: 1,
    fields: &[],
    globals: &[],
    calls: &["min"],
    strings: &[],
    run: RuleRun::Acts(player_calc_regen),
};

/// `float(float current, float stable, float regenfactor, float
/// regenframetime)`.
fn player_calc_regen(env: &mut RuleEnv, args: &[[u32; 3]]) -> anyhow::Result<Option<[u32; 3]>> {
    let [current, stable, factor, frametime] = [0, 1, 2, 3].map(|k| f32::from_bits(args[k][0]));
    if current > stable {
        return Ok(float(current));
    }
    if current > stable - 0.25 {
        return Ok(float(stable));
    }
    let r = env.call(0, &[arg(stable), arg(current + (stable - current) * factor * frametime)])?;
    Ok(Some([r[0], 0, 0]))
}

/// `player_calc_rot` (`server/player.qc`): `current` rotting toward
/// `stable` (by `rotfactor` × `rotframetime` of the gap, at least to
/// it); snapped to it within 0.25 above; unchanged below it. Switched by
/// `sv_rust_player_helpers`.
pub(super) const PLAYER_CALC_ROT: Rule = Rule {
    function: "player_calc_rot",
    cvar: "sv_rust_player_helpers",
    code: 0x65a4ca0b380fad69,
    parms: &[1, 1, 1, 1],
    returns: 1,
    fields: &[],
    globals: &[],
    calls: &["max"],
    strings: &[],
    run: RuleRun::Acts(player_calc_rot),
};

/// `float(float current, float stable, float rotfactor, float
/// rotframetime)`.
fn player_calc_rot(env: &mut RuleEnv, args: &[[u32; 3]]) -> anyhow::Result<Option<[u32; 3]>> {
    let [current, stable, factor, frametime] = [0, 1, 2, 3].map(|k| f32::from_bits(args[k][0]));
    if current < stable {
        return Ok(float(current));
    }
    if current < stable + 0.25 {
        return Ok(float(stable));
    }
    let r = env.call(0, &[arg(stable), arg(current + (stable - current) * factor * frametime)])?;
    Ok(Some([r[0], 0, 0]))
}

/// `player_real_customize` (`server/player.qc`): an entity only its
/// player `self` and those watching it (`clientcamera`) see. Switched by
/// `sv_rust_player_helpers`.
pub(super) const PLAYER_REAL_CUSTOMIZE: Rule = Rule {
    function: "player_real_customize",
    cvar: "sv_rust_player_helpers",
    code: 0x464d430894b3b311,
    parms: &[],
    returns: 1,
    fields: &["clientcamera"],
    globals: &["other", "self"],
    calls: &[],
    strings: &[],
    run: RuleRun::Acts(|env, _| {
        let (other, me) = (env.global(0), env.global(1));
        let seen = (env.field(other, 0)? == me && other != me) || other == me;
        Ok(float(if seen { 1.0 } else { 0.0 }))
    }),
};

/// `player_entity` (`server/player.qc`): the entity standing for `pl`:
/// for a player, the one the mode hooks say (`plugin_chain_player_entity`,
/// a vehicle for instance), else `pl`. Switched by
/// `sv_rust_player_helpers`.
pub(super) const PLAYER_ENTITY: Rule = Rule {
    function: "player_entity",
    cvar: "sv_rust_player_helpers",
    code: 0x8753846921ea700b,
    parms: &[1],
    returns: 1,
    fields: &["classname"],
    globals: &["plugin_chain_player_entity"],
    calls: &[],
    strings: &["player"],
    run: RuleRun::Acts(|env, args| {
        let pl = args[0][0];
        if env.field_is(pl, 0, b"player")? {
            let r = env.call_function(env.global(0) as usize, &[ent(pl)])?;
            return Ok(Some([r[0], 0, 0]));
        }
        Ok(Some([pl, 0, 0]))
    }),
};

/// `player_info_health_armor_update` (`server/player/info.qc`): every
/// client playing (`FL_CLIENT`, `classname` "player") sends its health
/// and armour again with its info entity (`entcs.SendFlags` bit 16).
/// Switched by `sv_rust_player_helpers`.
pub(super) const PLAYER_INFO_HEALTH_ARMOR_UPDATE: Rule = Rule {
    function: "player_info_health_armor_update",
    cvar: "sv_rust_player_helpers",
    code: 0xc2060dc01be7182d,
    parms: &[],
    returns: 0,
    fields: &["flags", "classname", "entcs", "SendFlags"],
    globals: &["client_max_count"],
    calls: &["nextent", "vm_num_for_edict"],
    strings: &["player"],
    run: RuleRun::Acts(player_info_health_armor_update),
};

/// `void(void)`.
fn player_info_health_armor_update(env: &mut RuleEnv, _: &[[u32; 3]]) -> anyhow::Result<Option<[u32; 3]>> {
    const FLAGS: usize = 0;
    const CLASSNAME: usize = 1;
    const ENTCS: usize = 2;
    const SENDFLAGS: usize = 3;
    const G_MAX: usize = 0;
    const F_NEXTENT: usize = 0;
    const F_NUM: usize = 1;
    let mut e = 0;
    loop {
        e = next_client(env, e, FLAGS, (F_NEXTENT, F_NUM), G_MAX)?;
        if e == 0 {
            break;
        }
        if env.field_is(e, CLASSNAME, b"player")? {
            let info = env.field(e, ENTCS)?;
            let flags = bitor(env.field_float(info, SENDFLAGS)?, 16);
            env.set_field_float(info, SENDFLAGS, flags)?;
        }
    }
    Ok(Some([env.vm.globals[0]; 3]))
}

/// `player_info_spec_update` (`server/player/info.qc`): the spectator
/// info of `pl` (its info entity's `weaponentity`), when it has one, is
/// sent whole again (`SendFlags` 1). Switched by `sv_rust_player_helpers`.
pub(super) const PLAYER_INFO_SPEC_UPDATE: Rule = Rule {
    function: "player_info_spec_update",
    cvar: "sv_rust_player_helpers",
    code: 0x17bb4d77b498227d,
    parms: &[1],
    returns: 0,
    fields: &["entcs", "weaponentity", "SendFlags"],
    globals: &[],
    calls: &[],
    strings: &[],
    run: RuleRun::Acts(|env, args| {
        let spec = env.field(env.field(args[0][0], 0)?, 1)?;
        if Vm::truth(spec) {
            env.set_field_float(spec, 2, 1.0)?;
        }
        Ok(Some([env.vm.globals[0]; 3]))
    }),
};

/// `team_index` (`client-server/team.qc`): a team colour's number,
/// 1 to 4 (`COLOR_TEAM1` … `COLOR_TEAM4`), 0 for none. Switched by
/// `sv_rust_player_helpers`.
pub(super) const TEAM_INDEX: Rule = Rule {
    function: "team_index",
    cvar: "sv_rust_player_helpers",
    code: 0xd383c764e09f7a72,
    parms: &[1],
    returns: 1,
    fields: &[],
    globals: &["COLOR_TEAM1", "COLOR_TEAM2", "COLOR_TEAM3", "COLOR_TEAM4"],
    calls: &[],
    strings: &[],
    run: RuleRun::Acts(|env, args| {
        let t = f32::from_bits(args[0][0]);
        let index = (0..4).find(|&k| t == env.global_float(k)).map_or(0.0, |k| (k + 1) as f32);
        Ok(float(index))
    }),
};

/// `team_color_code` (`client-server/team.qc`): a team colour's colour
/// code in text (`^1` red, `^4` blue, `^3` yellow, `^6` pink), `^7`
/// (white) for none. Switched by `sv_rust_player_helpers`.
pub(super) const TEAM_COLOR_CODE: Rule = Rule {
    function: "team_color_code",
    cvar: "sv_rust_player_helpers",
    code: 0xc72d56eda937ae53,
    parms: &[1],
    returns: 1,
    fields: &[],
    globals: &["COLOR_TEAM1", "COLOR_TEAM2", "COLOR_TEAM3", "COLOR_TEAM4"],
    calls: &[],
    strings: &["^1", "^4", "^3", "^6", "^7"],
    run: RuleRun::Acts(|env, args| {
        let t = f32::from_bits(args[0][0]);
        let k = (0..4).find(|&k| t == env.global_float(k)).unwrap_or(4);
        Ok(Some([env.string(k)[0], 0, 0]))
    }),
};

/// `client_put_to_spot` (`server/client.qc`): `self` put at spawn point
/// `spot`: its angles (not rolled), standing, moved there
/// (`teleport_origin_set`, no teleport time) and told its view angles
/// (`client_view_angles_set`). Switched by `sv_rust_player_setup`.
pub(super) const CLIENT_PUT_TO_SPOT: Rule = Rule {
    function: "client_put_to_spot",
    cvar: "sv_rust_player_setup",
    code: 0xfa489e40714736ec,
    parms: &[1],
    returns: 0,
    fields: &["angles", "crouch", "origin"],
    globals: &["self"],
    calls: &["teleport_origin_set", "client_view_angles_set"],
    strings: &[],
    run: RuleRun::Acts(client_put_to_spot),
};

/// `void(entity spot)`.
fn client_put_to_spot(env: &mut RuleEnv, args: &[[u32; 3]]) -> anyhow::Result<Option<[u32; 3]>> {
    const ANGLES: usize = 0;
    const CROUCH: usize = 1;
    const ORIGIN: usize = 2;
    const G_SELF: usize = 0;
    const F_TELEPORT: usize = 0;
    const F_VIEW: usize = 1;
    let spot = args[0][0];
    let me = env.global(G_SELF);
    let mut angles = env.field_vector(spot, ANGLES)?;
    angles[2] = 0;
    env.set_field_vec(me, ANGLES, angles.map(f32::from_bits))?;
    env.set_field_float(me, CROUCH, 0.0)?;
    let to = env.field_vector(spot, ORIGIN)?;
    env.call(F_TELEPORT, &[ent(me), to, arg(0.0)])?;
    let me = env.global(G_SELF);
    let angles = env.field_vector(me, ANGLES)?;
    env.call(F_VIEW, &[ent(me), angles])?;
    Ok(Some([env.vm.globals[0]; 3]))
}

/// `player_physics_setup` (`server/player.qc`): a player's move set up:
/// its move state forgotten (`physics_clear`), walking under the
/// QuakeC's control (`MOVETYPE_QCWALK` 128), a box that slides (`SOLID_SLIDEBOX`
/// 3), hitting solids and bodies (and player clips with
/// `g_playerclip_collisions`); its own clip group (1337) with
/// `player_independent`, else none; in teams, its team's when
/// teammates pass through each other (`g_sideview` or no
/// `g_player_team_collisions`). Switched by `sv_rust_player_setup`.
pub(super) const PLAYER_PHYSICS_SETUP: Rule = Rule {
    function: "player_physics_setup",
    cvar: "sv_rust_player_setup",
    code: 0x512ed32174b07058,
    parms: &[1],
    returns: 0,
    fields: &["movetype", "solid", "dphitcontentsmask", "clipgroup", "team"],
    globals: &["g_playerclip_collisions", "player_independent", "team_teams", "g_sideview", "g_player_team_collisions"],
    calls: &["physics_clear"],
    strings: &[],
    run: RuleRun::Acts(player_physics_setup),
};

/// `void(entity pl)`.
fn player_physics_setup(env: &mut RuleEnv, args: &[[u32; 3]]) -> anyhow::Result<Option<[u32; 3]>> {
    const MOVETYPE: usize = 0;
    const SOLID: usize = 1;
    const HITMASK: usize = 2;
    const CLIPGROUP: usize = 3;
    const TEAM: usize = 4;
    const G_PLAYERCLIP: usize = 0;
    const G_INDEPENDENT: usize = 1;
    const G_TEAMS: usize = 2;
    const G_SIDEVIEW: usize = 3;
    const G_TEAM_COLLISIONS: usize = 4;
    const F_PHYSICS_CLEAR: usize = 0;
    /// `VM_MOVETYPE_QCWALK`, `VM_SOLID_SLIDEBOX`, `VM_DPCONTENTS_SOLID |
    /// VM_DPCONTENTS_BODY`, `VM_DPCONTENTS_PLAYERCLIP`,
    /// `PLAYER_INDPENDENT_CLIPGROUP`.
    const QCWALK: f32 = 128.0;
    const SLIDEBOX: f32 = 3.0;
    const SOLID_BODY: f32 = 33.0;
    const PLAYERCLIP: i32 = 256;
    const INDEPENDENT: f32 = 1337.0;
    let pl = args[0][0];
    env.call(F_PHYSICS_CLEAR, &[ent(pl)])?;
    env.set_field_float(pl, MOVETYPE, QCWALK)?;
    env.set_field_float(pl, SOLID, SLIDEBOX)?;
    let clip = if env.global_true(G_PLAYERCLIP) { PLAYERCLIP } else { 0 };
    env.set_field_float(pl, HITMASK, bitor(SOLID_BODY, clip))?;
    env.set_field_float(pl, CLIPGROUP, if env.global_true(G_INDEPENDENT) { INDEPENDENT } else { 0.0 })?;
    if env.global_true(G_TEAMS) && (env.global_true(G_SIDEVIEW) || !env.global_true(G_TEAM_COLLISIONS)) {
        let team = env.field(pl, TEAM)?;
        env.set_field(pl, CLIPGROUP, team)?;
    }
    Ok(Some([env.vm.globals[0]; 3]))
}

/// `player_set_colors` (`server/player.qc`): player `pl`'s colours from
/// `_color` (pants the low 4 bits, shirt the high 4): in teams of more
/// than one, its pants colour for both; its team kept (`setcolor` may
/// change it). Switched by `sv_rust_player_setup`.
pub(super) const PLAYER_SET_COLORS: Rule = Rule {
    function: "player_set_colors",
    cvar: "sv_rust_player_setup",
    code: 0x307f7af22d769124,
    parms: &[1, 1],
    returns: 0,
    fields: &["team"],
    globals: &["team_teams"],
    calls: &["setcolor"],
    strings: &[],
    run: RuleRun::Acts(player_set_colors),
};

/// `void(entity pl, float _color)`.
fn player_set_colors(env: &mut RuleEnv, args: &[[u32; 3]]) -> anyhow::Result<Option<[u32; 3]>> {
    const TEAM: usize = 0;
    const G_TEAMS: usize = 0;
    const F_SETCOLOR: usize = 0;
    let (pl, color) = (args[0][0], f32::from_bits(args[1][0]));
    let pants = bitand(color, 0x0F);
    let shirt = bitand(color, 0xF0);
    let team = env.field(pl, TEAM)?;
    // `16 * pants + pants`, in the QuakeC's order.
    let c = if env.global_float(G_TEAMS) > 1.0 { 16.0 * pants + pants } else { shirt + pants };
    env.call(F_SETCOLOR, &[ent(pl), arg(c)])?;
    env.set_field(pl, TEAM, team)?;
    Ok(Some([env.vm.globals[0]; 3]))
}

/// `player_set_team` (`server/player.qc`): player `pl` put in team
/// number `t` (1 to 4, `team_from_index`; nothing for none), the change
/// from team number `s` told to all unless `noprint`; its score and
/// model brought up to date (`score_touch`, `player_body_reset`).
/// Switched by `sv_rust_player_setup`.
pub(super) const PLAYER_SET_TEAM: Rule = Rule {
    function: "player_set_team",
    cvar: "sv_rust_player_setup",
    code: 0x29154600b5797d63,
    parms: &[1, 1, 1, 1],
    returns: 0,
    fields: &["team", "netname"],
    globals: &[],
    calls: &["team_from_index", "team_name_by_no", "print_all", "score_touch", "player_body_reset"],
    strings: &["{1}^7 has changed from {2} to {3}"],
    run: RuleRun::Acts(player_set_team),
};

/// `void(entity pl, float t, float s, float noprint)`.
fn player_set_team(env: &mut RuleEnv, args: &[[u32; 3]]) -> anyhow::Result<Option<[u32; 3]>> {
    const TEAM: usize = 0;
    const NETNAME: usize = 1;
    const F_FROM_INDEX: usize = 0;
    const F_NAME: usize = 1;
    const F_PRINT_ALL: usize = 2;
    const F_SCORE_TOUCH: usize = 3;
    const F_BODY_RESET: usize = 4;
    const S_CHANGED: usize = 0;
    /// `PRINT_INFO`.
    const PRINT_INFO: f32 = 1.0;
    let (pl, t, s, noprint) = (args[0][0], f32::from_bits(args[1][0]), args[2], args[3][0]);
    let team = env.call(F_FROM_INDEX, &[arg(t - 1.0)])?[0];
    if !Vm::truth(team) {
        return Ok(Some([env.vm.globals[0]; 3]));
    }
    env.set_field(pl, TEAM, team)?;
    if !Vm::truth(noprint) && t != f32::from_bits(s[0]) {
        let name = env.field(pl, NETNAME)?;
        let from = env.call(F_NAME, &[s])?[0];
        let to = env.call(F_NAME, &[arg(t)])?[0];
        let text = env.string(S_CHANGED);
        env.call(F_PRINT_ALL, &[arg(PRINT_INFO), text, [name, 0, 0], [from, 0, 0], [to, 0, 0]])?;
    }
    env.call(F_SCORE_TOUCH, &[ent(pl)])?;
    env.call(F_BODY_RESET, &[ent(pl)])?;
    Ok(Some([env.vm.globals[0]; 3]))
}

/// `player_obituary_print_all` (`server/player.qc`): an obituary told
/// to all (`print_all`, `PRINT_INFO`), with `g_player_obituary` and
/// without notifications (`sv_notification_type`). Switched by
/// `sv_rust_player_setup`.
pub(super) const PLAYER_OBITUARY_PRINT_ALL: Rule = Rule {
    function: "player_obituary_print_all",
    cvar: "sv_rust_player_setup",
    code: 0xba30af99fc2f8538,
    parms: &[1, 1, 1, 1],
    returns: 0,
    fields: &[],
    globals: &["g_player_obituary", "sv_notification_type"],
    calls: &["print_all"],
    strings: &[],
    run: RuleRun::Acts(|env, args| {
        if env.global_true(0) && !env.global_true(1) {
            env.call(0, &[arg(1.0), args[0], args[1], args[2], args[3]])?;
        }
        Ok(Some([env.vm.globals[0]; 3]))
    }),
};

/// `player_obituary_print_center` (`server/player.qc`): an obituary in
/// the middle of `to`'s screen and its spectators' (`print_to_spec`,
/// `PRINT_CENTER`), without notifications (`sv_notification_type`).
/// Switched by `sv_rust_player_setup`.
pub(super) const PLAYER_OBITUARY_PRINT_CENTER: Rule = Rule {
    function: "player_obituary_print_center",
    cvar: "sv_rust_player_setup",
    code: 0xc4a032804a1522f4,
    parms: &[1, 1, 1, 1, 1],
    returns: 0,
    fields: &[],
    globals: &["sv_notification_type"],
    calls: &["print_to_spec"],
    strings: &[],
    run: RuleRun::Acts(|env, args| {
        if !env.global_true(0) {
            env.call(0, &[args[0], arg(0.0), args[1], args[2], args[3], args[4]])?;
        }
        Ok(Some([env.vm.globals[0]; 3]))
    }),
};

/// `player_to_spec` (`server/player.qc`): `player` made an observer, if
/// it plays (or spectates with a team of 0 or more), outside campaigns
/// and unless a mode forbids spectators (`plugin_forbid_specatators`):
/// as `self`, its state cleared (`player_clear(FALSE)`) and its body
/// removed, its class "observer", warned with `spectator_block` that it
/// will be kicked after `g_maxplayers_spectator_blocktime` seconds, put
/// back in the world (`PutClientInServer`) with its voice set up; then,
/// `self` restored, the spectator note updated, the teams audited in
/// team games, and its leaving handled (`player_leave`). Switched by
/// `sv_rust_player_setup`.
pub(super) const PLAYER_TO_SPEC: Rule = Rule {
    function: "player_to_spec",
    cvar: "sv_rust_player_setup",
    code: 0x2809ff20cfc3f286,
    parms: &[1],
    returns: 0,
    fields: &["classname", "team"],
    globals: &["self", "g_campaign", "spectator_block", "g_maxplayers_spectator_blocktime", "team_teams"],
    calls: &[
        "plugin_forbid_specatators",
        "player_clear",
        "player_body_remove",
        "vm_ftos",
        "vm_strcat",
        "vm_sprint",
        "PutClientInServer",
        "voip_setup",
        "spectator_note_update",
        "team_balance_audit",
        "player_leave",
    ],
    strings: &[
        "player",
        "spectator",
        "observer",
        "^7You have to become a player within the next ",
        " seconds, otherwise you will be kicked, because spectators aren't allowed at this time!\n",
    ],
    run: RuleRun::Acts(player_to_spec),
};

/// `void(entity player)`.
fn player_to_spec(env: &mut RuleEnv, args: &[[u32; 3]]) -> anyhow::Result<Option<[u32; 3]>> {
    const CLASSNAME: usize = 0;
    const TEAM: usize = 1;
    const G_SELF: usize = 0;
    const G_CAMPAIGN: usize = 1;
    const G_BLOCK: usize = 2;
    const G_BLOCKTIME: usize = 3;
    const G_TEAMS: usize = 4;
    const F_FORBID: usize = 0;
    const F_CLEAR: usize = 1;
    const F_BODY_REMOVE: usize = 2;
    const F_FTOS: usize = 3;
    const F_STRCAT: usize = 4;
    const F_SPRINT: usize = 5;
    const F_PUT: usize = 6;
    const F_VOIP: usize = 7;
    const F_NOTE: usize = 8;
    const F_AUDIT: usize = 9;
    const F_LEAVE: usize = 10;
    const S_OBSERVER: usize = 2;
    const S_WARN1: usize = 3;
    const S_WARN2: usize = 4;
    let player = args[0][0];
    let playing = env.field_is(player, CLASSNAME, b"player")?
        || (env.field_is(player, CLASSNAME, b"spectator")? && env.field_float(player, TEAM)? >= 0.0);
    if !playing || env.global_true(G_CAMPAIGN) || Vm::truth(env.call(F_FORBID, &[])?[0]) {
        return Ok(Some([env.vm.globals[0]; 3]));
    }
    let oldself = env.global(G_SELF);
    env.set_global(G_SELF, player);
    env.call(F_CLEAR, &[arg(0.0)])?;
    env.call(F_BODY_REMOVE, &[])?;
    let observer = env.string(S_OBSERVER)[0];
    env.set_field(player, CLASSNAME, observer)?;
    if env.global_true(G_BLOCK) {
        let secs = env.call(F_FTOS, &[arg(env.global_float(G_BLOCKTIME))])?;
        let text = env.call(F_STRCAT, &[env.string(S_WARN1), secs, env.string(S_WARN2)])?;
        env.call(F_SPRINT, &[ent(player), text])?;
    }
    env.call(F_PUT, &[])?;
    let me = env.global(G_SELF);
    env.call(F_VOIP, &[ent(me)])?;
    env.set_global(G_SELF, oldself);
    env.call(F_NOTE, &[])?;
    if env.global_true(G_TEAMS) {
        env.call(F_AUDIT, &[arg(0.0)])?;
    }
    env.call(F_LEAVE, &[])?;
    Ok(Some([env.vm.globals[0]; 3]))
}

/// `player_spawn` (`server/player.qc`): player `self` (re)born at
/// `spot`: cleared (`player_clear`), debris set up, its move, flags,
/// damage, effects (but the teleport bit), air, touch and push set; its
/// body spawned or shown; the start ammo, health, armor and weapons
/// unless a mode equips it (`plugin_chain_player_equip_handle`), the
/// start items; the spawn shield and the rot and regeneration pauses
/// (lengthened by the countdown before the match); its state reset and
/// put at the spot (`client_put_to_spot`); its sizes, model, idle
/// animation, gun and effects; then the modes' hook
/// (`plugin_chain_player_spawn`), which may abort it: a player still
/// gets its camera, the spawn sound (`g_spawnsound`) and its weapons
/// chosen (the best carried, the previous one by `cl_weaponpriority`).
/// The real players are counted (`g_reset_on_join` restarts the match
/// when the count is reached) and the spot's targets used. Switched by
/// `sv_rust_player_setup`.
pub(super) const PLAYER_SPAWN: Rule = Rule {
    function: "player_spawn",
    cvar: "sv_rust_player_setup",
    code: 0x28ba606c5b2f4df7,
    parms: &[1],
    returns: 0,
    fields: &[
        "debris",
        "triggerhurttime",
        "iscreature",
        "delay",
        "respawntime",
        "flags",
        "takedamage",
        "effects",
        "air_finished",
        "touch",
        "pushfactor",
        "body",
        "nextthink",
        "dead_frame",
        "items",
        "spawnshieldtime",
        "pauserotarmor_finished",
        "pauserothealth_finished",
        "pauserotfuel_finished",
        "pauseregen_finished",
        "damageforcescale",
        "death_time",
        "alpha",
        "fade_time",
        "pain_frame",
        "pain_finished",
        "pushltime",
        "think",
        "dmg_team",
        "deadflag",
        "velocity",
        "avelocity",
        "punchangle",
        "punchvector",
        "oldvelocity",
        "fire_endtime",
        "customizeentityforclient",
        "playermodel",
        "playermodel_save",
        "anim_idle",
        "spawnorigin",
        "origin",
        "event_damage",
        "bot_attack",
        "button0",
        "button2",
        "button3",
        "killcount",
        "classname",
        "wasplayer",
        "switchweapon",
        "cnt",
        "cvar_cl_weaponpriority",
        "weapon",
        "weaponname",
        "ammo_shells",
        "ammo_nails",
        "ammo_rockets",
        "ammo_cells",
        "ammo_fuel",
        "health",
        "armorvalue",
        "weapons",
        "weapons_extra",
    ],
    globals: &[
        "self",
        "g_player_debris",
        "time",
        "g_player_pushfactor",
        "player_start_items",
        "g_spawnshieldtime",
        "g_balance_pause_armor_rot_spawn",
        "g_balance_pause_health_rot_spawn",
        "g_balance_pause_fuel_rot_spawn",
        "g_balance_pause_health_regen_spawn",
        "map_restart_active",
        "map_starttime",
        "msg_entity",
        "PL_VIEW_OFS",
        "PL_CROUCH_VIEW_OFS",
        "PL_MIN",
        "PL_MAX",
        "PL_CROUCH_MIN",
        "PL_CROUCH_MAX",
        "other",
        "g_spawnsound",
        "client_max_count",
        "warmup_active",
        "map_finished",
        "player_real_count",
        "g_reset_on_join",
        "activator",
        "player_start_ammo_shells",
        "player_start_ammo_nails",
        "player_start_ammo_rockets",
        "player_start_ammo_cells",
        "player_start_ammo_fuel",
        "player_start_health",
        "player_start_armorvalue",
        "player_start_weapons",
        "player_start_weapons_extra",
        "DEAD_NO",
    ],
    calls: &[
        "player_clear",
        "debris_setup",
        "player_physics_setup",
        "push_touch",
        "player_body_spawn",
        "player_dmg_inflictor_setup",
        "setmodel",
        "plugin_chain_player_equip_handle",
        "client_put_to_spot",
        "player_real_customize",
        "physics_set_view_offsets",
        "physics_set_sizes",
        "vm_strcat",
        "player_body_model_setup",
        "player_body_animation_set",
        "player_damage",
        "weapon_model_spawn",
        "player_effects",
        "plugin_chain_player_spawn",
        "spectator_camera_setup",
        "vm_sound",
        "weapon_carried",
        "weapon_best",
        "weaypon_cycle_get",
        "nextent",
        "vm_num_for_edict",
        "clienttype",
        "ready_restart",
        "trigger_use_targets",
    ],
    strings: &["", "null", "misc/spawn.wav"],
    run: RuleRun::Acts(player_spawn),
};

fn player_spawn(env: &mut RuleEnv, args: &[[u32; 3]]) -> anyhow::Result<Option<[u32; 3]>> {
    // Fields.
    const DEBRIS: usize = 0;
    const TRIGGERHURTTIME: usize = 1;
    const ISCREATURE: usize = 2;
    const DELAY: usize = 3;
    const RESPAWNTIME: usize = 4;
    const FLAGS: usize = 5;
    const TAKEDAMAGE: usize = 6;
    const EFFECTS: usize = 7;
    const AIR_FINISHED: usize = 8;
    const TOUCH: usize = 9;
    const PUSHFACTOR: usize = 10;
    const BODY: usize = 11;
    const NEXTTHINK: usize = 12;
    const DEAD_FRAME: usize = 13;
    const ITEMS: usize = 14;
    const SPAWNSHIELDTIME: usize = 15;
    const PAUSES: [usize; 4] = [16, 17, 18, 19];
    const DAMAGEFORCESCALE: usize = 20;
    const ZEROED: [usize; 6] = [21, 22, 23, 24, 25, 26];
    const ALPHA: usize = 22;
    const THINK: usize = 27;
    const DMG_TEAM: usize = 28;
    const DEADFLAG: usize = 29;
    const STILL: [usize; 4] = [30, 31, 32, 33];
    const VELOCITY: usize = 30;
    const OLDVELOCITY: usize = 34;
    const FIRE_ENDTIME: usize = 35;
    const CUSTOMIZE: usize = 36;
    const PLAYERMODEL: usize = 37;
    const PLAYERMODEL_SAVE: usize = 38;
    const ANIM_IDLE: usize = 39;
    const SPAWNORIGIN: usize = 40;
    const ORIGIN: usize = 41;
    const EVENT_DAMAGE: usize = 42;
    const BOT_ATTACK: usize = 43;
    const BUTTONS: [usize; 3] = [46, 45, 44];
    const KILLCOUNT: usize = 47;
    const CLASSNAME: usize = 48;
    const WASPLAYER: usize = 49;
    const SWITCHWEAPON: usize = 50;
    const CNT: usize = 51;
    const WEAPONPRIORITY: usize = 52;
    const WEAPON: usize = 53;
    const WEAPONNAME: usize = 54;
    /// `ammo_shells` to `weapons_extra`, set from `player_start_*`.
    const START: usize = 55;
    // Globals.
    const G_SELF: usize = 0;
    const G_DEBRIS: usize = 1;
    const G_TIME: usize = 2;
    const G_PUSHFACTOR: usize = 3;
    const G_START_ITEMS: usize = 4;
    const G_SPAWNSHIELDTIME: usize = 5;
    const G_PAUSES: [usize; 4] = [6, 7, 8, 9];
    const G_RESTART_ACTIVE: usize = 10;
    const G_STARTTIME: usize = 11;
    const G_MSG: usize = 12;
    const G_VIEW_OFS: usize = 13;
    const G_SIZES: usize = 15;
    const G_OTHER: usize = 19;
    const G_SPAWNSOUND: usize = 20;
    const G_MAX: usize = 21;
    const G_WARMUP: usize = 22;
    const G_FINISHED: usize = 23;
    const G_REAL_COUNT: usize = 24;
    const G_RESET_ON_JOIN: usize = 25;
    const G_ACTIVATOR: usize = 26;
    /// `player_start_ammo_shells` to `player_start_weapons_extra`.
    const G_START: usize = 27;
    const G_DEAD_NO: usize = 36;
    // Calls.
    const F_CLEAR: usize = 0;
    const F_DEBRIS: usize = 1;
    const F_PHYSICS: usize = 2;
    const F_PUSH_TOUCH: usize = 3;
    const F_BODY_SPAWN: usize = 4;
    const F_INFLICTOR: usize = 5;
    const F_SETMODEL: usize = 6;
    const F_EQUIP: usize = 7;
    const F_PUT: usize = 8;
    const F_CUSTOMIZE: usize = 9;
    const F_VIEW_OFS: usize = 10;
    const F_SIZES: usize = 11;
    const F_STRCAT: usize = 12;
    const F_MODEL: usize = 13;
    const F_ANIM: usize = 14;
    const F_DAMAGE: usize = 15;
    const F_GUN: usize = 16;
    const F_EFFECTS: usize = 17;
    const F_HOOK: usize = 18;
    const F_CAMERA: usize = 19;
    const F_SOUND: usize = 20;
    const F_CARRIED: usize = 21;
    const F_BEST: usize = 22;
    const F_CYCLE: usize = 23;
    const F_NEXT: usize = 24;
    const F_NUM: usize = 25;
    const F_CLIENTTYPE: usize = 26;
    const F_RESTART: usize = 27;
    const F_USE_TARGETS: usize = 28;
    /// `FLAG_CLIENT`, `DAMAGE_AIM`, `VM_EF_TELEPORT_BIT`, `VM_EF_NODRAW`,
    /// `CHAN_TRIGGER`, `VOL_BASE`, `ATTN_NORM`, `CLIENTTYPE_REAL`.
    const FLAG_CLIENT: f32 = 8.0;
    const DAMAGE_AIM: f32 = 2.0;
    const EF_TELEPORT_BIT: i32 = 2097152;
    const EF_NODRAW: i32 = 16;
    const CHAN_TRIGGER: f32 = 3.0;
    const VOL_BASE: f32 = 0.7;
    const ATTN_NORM: f32 = 0.5;
    const CLIENTTYPE_REAL: f32 = 1.0;
    let spot = args[0];
    env.call(F_CLEAR, &[arg(0.0)])?;
    let me = env.global(G_SELF);
    let debris = env.global(G_DEBRIS);
    env.set_field(me, DEBRIS, debris)?;
    if !env.vm.string(debris as i32).is_empty() {
        env.call(F_DEBRIS, &[])?;
    }
    let me = env.global(G_SELF);
    env.set_field_float(me, TRIGGERHURTTIME, 0.0)?;
    env.set_field_float(me, ISCREATURE, 1.0)?;
    env.set_field_float(me, DELAY, 0.0)?;
    env.set_field_float(me, RESPAWNTIME, env.global_float(G_TIME))?;
    env.call(F_PHYSICS, &[ent(me)])?;
    let me = env.global(G_SELF);
    env.set_field_float(me, FLAGS, FLAG_CLIENT)?;
    env.set_field_float(me, TAKEDAMAGE, DAMAGE_AIM)?;
    let effects = env.field_float(me, EFFECTS)?;
    env.set_field_float(me, EFFECTS, bitand(effects, EF_TELEPORT_BIT))?;
    env.set_field_float(me, AIR_FINISHED, env.global_float(G_TIME) + 12.0)?;
    env.set_field(me, TOUCH, env.function(F_PUSH_TOUCH))?;
    env.set_field(me, PUSHFACTOR, env.global(G_PUSHFACTOR))?;
    let body = env.field(me, BODY)?;
    if body == 0 {
        env.call(F_BODY_SPAWN, &[ent(0)])?;
    } else {
        let effects = env.field_float(body, EFFECTS)?;
        env.set_field_float(body, EFFECTS, bitand(effects, !EF_NODRAW))?;
    }
    env.call(F_INFLICTOR, &[])?;
    let me = env.global(G_SELF);
    let body = env.field(me, BODY)?;
    env.set_field_float(body, NEXTTHINK, 0.0)?;
    let body = env.field(me, BODY)?;
    env.set_field_float(body, DEAD_FRAME, -1.0)?;
    let null = env.string(1);
    env.call(F_SETMODEL, &[ent(me), null])?;
    if !Vm::truth(env.call(F_EQUIP, &[])?[0]) {
        let me = env.global(G_SELF);
        for k in 0..9 {
            env.set_field(me, START + k, env.global(G_START + k))?;
        }
    }
    let me = env.global(G_SELF);
    env.set_field(me, ITEMS, env.global(G_START_ITEMS))?;
    let time = env.global_float(G_TIME);
    env.set_field_float(me, SPAWNSHIELDTIME, time + env.global_float(G_SPAWNSHIELDTIME))?;
    for (f, g) in PAUSES.into_iter().zip(G_PAUSES) {
        env.set_field_float(me, f, time + env.global_float(g))?;
    }
    if !env.global_true(G_RESTART_ACTIVE) && time < env.global_float(G_STARTTIME) {
        // The fuel pause is not lengthened.
        for f in [SPAWNSHIELDTIME, PAUSES[0], PAUSES[1], PAUSES[3]] {
            let v = env.field_float(me, f)?;
            let wait = env.global_float(G_STARTTIME) - env.global_float(G_TIME);
            env.set_field_float(me, f, v + wait)?;
        }
    }
    env.set_field_float(me, DAMAGEFORCESCALE, 2.0)?;
    for f in ZEROED {
        env.set_field_float(me, f, 0.0)?;
    }
    env.set_field(me, THINK, 0)?;
    env.set_field_float(me, NEXTTHINK, 0.0)?;
    env.set_field_float(me, DMG_TEAM, 0.0)?;
    env.set_field(me, DEADFLAG, env.global(G_DEAD_NO))?;
    env.call(F_PUT, &[spot])?;
    let me = env.global(G_SELF);
    for f in STILL {
        env.set_field_vec(me, f, [0.0; 3])?;
    }
    let v = env.field_vector(me, VELOCITY)?;
    env.set_field_vec(me, OLDVELOCITY, v.map(f32::from_bits))?;
    env.set_field_float(me, FIRE_ENDTIME, -1.0)?;
    env.set_global(G_MSG, me);
    env.set_field(me, CUSTOMIZE, env.function(F_CUSTOMIZE))?;
    let (view, crouch) = (vec3(env.global_vec(G_VIEW_OFS)), vec3(env.global_vec(G_VIEW_OFS + 1)));
    env.call(F_VIEW_OFS, &[ent(me), view, crouch])?;
    let me = env.global(G_SELF);
    let sizes: Vec<[u32; 3]> = (0..4).map(|k| vec3(env.global_vec(G_SIZES + k))).collect();
    env.call(F_SIZES, &[ent(me), sizes[0], sizes[1], sizes[2], sizes[3]])?;
    let me = env.global(G_SELF);
    if env.vm.string(env.field(me, PLAYERMODEL)? as i32).is_empty() {
        let save = env.field(me, PLAYERMODEL_SAVE)?;
        if !env.vm.string(save as i32).is_empty() {
            let copy = env.call(F_STRCAT, &[[save, 0, 0]])?[0];
            env.set_field(me, PLAYERMODEL, copy)?;
        }
    }
    env.call(F_MODEL, &[])?;
    let me = env.global(G_SELF);
    let empty = env.string(0)[0];
    env.set_field(me, PLAYERMODEL, empty)?;
    let idle = env.field_ofs(ANIM_IDLE);
    env.call(F_ANIM, &[ent(me), [idle, idle + 1, idle + 2], arg(1.0), arg(0.0), arg(1.0), arg(2.0)])?;
    let me = env.global(G_SELF);
    let origin = env.field_vector(spot[0], ORIGIN)?;
    env.set_field_vec(me, SPAWNORIGIN, origin.map(f32::from_bits))?;
    env.set_field(me, EVENT_DAMAGE, env.function(F_DAMAGE))?;
    env.set_field_float(me, BOT_ATTACK, 1.0)?;
    for f in BUTTONS {
        env.set_field_float(me, f, 0.0)?;
    }
    if env.field_float(me, KILLCOUNT)? == -666.0 {
        env.set_field_float(me, KILLCOUNT, 0.0)?;
    }
    env.call(F_GUN, &[])?;
    let me = env.global(G_SELF);
    env.set_field_float(me, ALPHA, 1.0)?;
    let (oldself, oldother) = (me, env.global(G_OTHER));
    env.call(F_EFFECTS, &[])?;
    env.call(F_HOOK, &[spot])?;
    let me = env.global(G_SELF);
    if env.field_is(me, CLASSNAME, b"player")? {
        env.call(F_CAMERA, &[])?;
        let me = env.global(G_SELF);
        if env.global_true(G_SPAWNSOUND) {
            let sample = env.string(2);
            env.call(F_SOUND, &[ent(me), arg(CHAN_TRIGGER), sample, arg(VOL_BASE), arg(ATTN_NORM)])?;
        }
        let me = env.global(G_SELF);
        env.set_field_float(me, WASPLAYER, 1.0)?;
        let carried = |env: &mut RuleEnv, me: u32, w: f32| -> anyhow::Result<bool> {
            Ok(Vm::truth(env.call(F_CARRIED, &[ent(me), arg(w), arg(1.0), arg(0.0)])?[0]))
        };
        let switch = env.field_float(me, SWITCHWEAPON)?;
        if switch == 0.0 || !carried(env, me, switch)? {
            let me = env.global(G_SELF);
            let best = env.call(F_BEST, &[ent(me)])?[0];
            env.set_field(me, SWITCHWEAPON, best)?;
        }
        let me = env.global(G_SELF);
        let cnt = env.field_float(me, CNT)?;
        if cnt == 0.0 || cnt == env.field_float(me, SWITCHWEAPON)? || !carried(env, me, env.field_float(me, CNT)?)? {
            let me = env.global(G_SELF);
            let priority = [env.field(me, WEAPONPRIORITY)?, 0, 0];
            let w = env.call(F_CYCLE, &[ent(me), priority, arg(-1.0), arg(-1.0), arg(0.0)])?[0];
            env.set_field(me, CNT, w)?;
        }
        let me = env.global(G_SELF);
        env.set_field_float(me, WEAPON, 0.0)?;
        let empty = env.string(0)[0];
        env.set_field(me, WEAPONNAME, empty)?;
    }
    let mut n = 0.0f32;
    let mut e = 0;
    loop {
        e = env.call(F_NEXT, &[ent(e)])?[0];
        if e == 0 || !(f32::from_bits(env.call(F_NUM, &[ent(e)])?[0]) <= env.global_float(G_MAX)) {
            break;
        }
        if bitand(env.field_float(e, FLAGS)?, FLAG_CLIENT as i32) != 0.0
            && f32::from_bits(env.call(F_CLIENTTYPE, &[ent(e)])?[0]) == CLIENTTYPE_REAL
            && env.field_is(e, CLASSNAME, b"player")?
        {
            n += 1.0;
        }
    }
    if !env.global_true(G_WARMUP)
        && !env.global_true(G_FINISHED)
        && n > env.global_float(G_REAL_COUNT)
        && env.global_true(G_RESET_ON_JOIN)
        && n == env.global_float(G_RESET_ON_JOIN)
    {
        env.call(F_RESTART, &[])?;
    }
    env.set_global_float(G_REAL_COUNT, n);
    env.set_global(G_SELF, spot[0]);
    env.set_global(G_OTHER, spot[0]);
    env.set_global(G_ACTIVATOR, oldself);
    env.call(F_USE_TARGETS, &[])?;
    env.set_global(G_ACTIVATOR, 0);
    env.set_global(G_SELF, oldself);
    env.set_global(G_OTHER, oldother);
    Ok(Some([env.vm.globals[0]; 3]))
}

/// `player_leave` (`server/player.qc`): player `self` leaves the game
/// (to spectate or gone): the real players counted again
/// (`g_endmatch_on_leave` ends the match, `timelimit` -1, when the count
/// falls to it), its stats kept (`stat_player_add`), its score cleared,
/// its winning and ready marks dropped (`ready_count`), and its damage
/// inflictor removed when its own, else forgotten and fixed
/// (`player_dmg_inflictor_fix`). Switched by `sv_rust_player_setup`.
pub(super) const PLAYER_LEAVE: Rule = Rule {
    function: "player_leave",
    cvar: "sv_rust_player_setup",
    code: 0xeb1dc71983f37d4b,
    parms: &[],
    returns: 0,
    fields: &["flags", "classname", "scorekeeper", "winning", "ready", "dmg_inflictor", "owner"],
    globals: &["self", "client_max_count", "warmup_active", "map_finished", "player_real_count", "g_endmatch_on_leave"],
    calls: &[
        "nextent",
        "vm_num_for_edict",
        "clienttype",
        "cvar_set",
        "stat_player_add",
        "score_clear",
        "ready_count",
        "wasfreed",
        "remove",
        "player_dmg_inflictor_fix",
    ],
    strings: &["timelimit", "-1"],
    run: RuleRun::Acts(|env, _| {
        const FLAGS: usize = 0;
        const CLASSNAME: usize = 1;
        const SCOREKEEPER: usize = 2;
        const WINNING: usize = 3;
        const READY: usize = 4;
        const INFLICTOR: usize = 5;
        const OWNER: usize = 6;
        const G_SELF: usize = 0;
        const G_MAX: usize = 1;
        const G_WARMUP: usize = 2;
        const G_FINISHED: usize = 3;
        const G_REAL_COUNT: usize = 4;
        const G_ENDMATCH: usize = 5;
        const F_NEXT: usize = 0;
        const F_NUM: usize = 1;
        const F_CLIENTTYPE: usize = 2;
        const F_CVAR_SET: usize = 3;
        const F_STAT: usize = 4;
        const F_SCORE_CLEAR: usize = 5;
        const F_READY_COUNT: usize = 6;
        const F_WASFREED: usize = 7;
        const F_REMOVE: usize = 8;
        const F_FIX: usize = 9;
        const FLAG_CLIENT: i32 = 8;
        const CLIENTTYPE_REAL: f32 = 1.0;
        let mut n = 0.0f32;
        let mut e = 0;
        loop {
            e = env.call(F_NEXT, &[ent(e)])?[0];
            if e == 0 || !(f32::from_bits(env.call(F_NUM, &[ent(e)])?[0]) <= env.global_float(G_MAX)) {
                break;
            }
            if bitand(env.field_float(e, FLAGS)?, FLAG_CLIENT) != 0.0
                && f32::from_bits(env.call(F_CLIENTTYPE, &[ent(e)])?[0]) == CLIENTTYPE_REAL
                && env.field_is(e, CLASSNAME, b"player")?
            {
                n += 1.0;
            }
        }
        if !env.global_true(G_WARMUP)
            && !env.global_true(G_FINISHED)
            && n < env.global_float(G_REAL_COUNT)
            && env.global_true(G_ENDMATCH)
            && n <= env.global_float(G_ENDMATCH)
        {
            let (name, value) = (env.string(0), env.string(1));
            env.call(F_CVAR_SET, &[name, value])?;
        }
        env.set_global_float(G_REAL_COUNT, n);
        let me = env.global(G_SELF);
        env.call(F_STAT, &[ent(me)])?;
        let me = env.global(G_SELF);
        if env.field(me, SCOREKEEPER)? != 0 {
            env.call(F_SCORE_CLEAR, &[ent(me)])?;
        }
        let me = env.global(G_SELF);
        env.set_field_float(me, WINNING, 0.0)?;
        env.set_field_float(me, READY, 0.0)?;
        env.call(F_READY_COUNT, &[])?;
        let me = env.global(G_SELF);
        let inflictor = env.field(me, INFLICTOR)?;
        if inflictor != 0 {
            let own = env.field_is(inflictor, CLASSNAME, b"dmg_inflictor")?
                && env.field(inflictor, OWNER)? == me
                && !Vm::truth(env.call(F_WASFREED, &[ent(inflictor)])?[0]);
            let me = env.global(G_SELF);
            if own {
                let inflictor = env.field(me, INFLICTOR)?;
                env.call(F_REMOVE, &[ent(inflictor)])?;
                let me = env.global(G_SELF);
                env.set_field(me, INFLICTOR, 0)?;
            } else {
                env.set_field(me, INFLICTOR, 0)?;
                env.call(F_FIX, &[])?;
            }
        }
        Ok(Some([env.vm.globals[0]; 3]))
    }),
};

/// `player_name` (`server/player.qc`): the name shown for `p`: in team
/// games out of the intermission, a player's name decolorized after its
/// team's colour code; else its name as is. Switched by
/// `sv_rust_player_helpers`.
pub(super) const PLAYER_NAME: Rule = Rule {
    function: "player_name",
    cvar: "sv_rust_player_helpers",
    code: 0xf4366f0dd4dde976,
    parms: &[1],
    returns: 1,
    fields: &["classname", "team", "netname"],
    globals: &["team_teams", "map_intermission_running"],
    calls: &["team_color_code", "vm_strdecolorize", "vm_strcat"],
    strings: &[],
    run: RuleRun::Acts(|env, args| {
        let p = args[0][0];
        if env.global_true(0) && !env.global_true(1) && env.field_is(p, 0, b"player")? {
            let code = env.call(0, &[arg(env.field_float(p, 1)?)])?;
            let name = env.field(p, 2)?;
            let plain = env.call(1, &[[name, 0, 0]])?;
            let r = env.call(2, &[code, plain])?;
            return Ok(Some([r[0], 0, 0]));
        }
        Ok(Some([env.field(p, 2)?, 0, 0]))
    }),
};

/// `NET_BOUND_TO_BYTE` (`server/net.qh`): a health or armour value as a
/// byte: itself below 251, else 251 to 255 for the ranges up to 500,
/// 1000, 2000, 5000 and beyond.
fn net_bound_to_byte(x: f32) -> f32 {
    if x < 251.0 {
        x
    } else if x < 500.0 {
        251.0
    } else if x < 1000.0 {
        252.0
    } else if x < 2000.0 {
        253.0
    } else if x < 5000.0 {
        254.0
    } else {
        255.0
    }
}

/// `player_info_send` (`server/player/info.qc`): info entity `self` of
/// a player sent to `to`: `NET_CSQC_ENTCS` and the parts asked (`sf`,
/// its 5 low bits): with 64 when the entity is bright (the position
/// parts are sent only then), 160 for a teammate, 128 when the modes let
/// `to` see its health (`plugin_chain_PlayerCanSeeHealthFor`); then the
/// owner's and followed entity's numbers, the position and yaw, the
/// height, the health and armour as bytes (`NET_BOUND_TO_BYTE`).
/// Switched by `sv_rust_player_info`.
pub(super) const PLAYER_INFO_SEND: Rule = Rule {
    function: "player_info_send",
    cvar: "sv_rust_player_info",
    code: 0xa5dfe6ccddb7ce81,
    parms: &[1, 1],
    returns: 1,
    fields: &["owner", "effects", "team", "enemy", "origin", "angles", "view_ofs", "health", "armorvalue"],
    globals: &["self", "team_teams"],
    calls: &["vm_WriteByte", "plugin_chain_PlayerCanSeeHealthFor", "vm_num_for_edict", "vm_WriteShort"],
    strings: &[],
    run: RuleRun::Acts(|env, args| {
        const OWNER: usize = 0;
        const EFFECTS: usize = 1;
        const TEAM: usize = 2;
        const ENEMY: usize = 3;
        const ORIGIN: usize = 4;
        const ANGLES: usize = 5;
        const VIEW_OFS: usize = 6;
        const HEALTH: usize = 7;
        const ARMORVALUE: usize = 8;
        const F_BYTE: usize = 0;
        const F_CAN_SEE: usize = 1;
        const F_NUM: usize = 2;
        const F_SHORT: usize = 3;
        /// `MSG_ENTITY`, `NET_CSQC_ENTCS`, `VM_EF_FULLBRIGHT`.
        const MSG_ENTITY: f32 = 5.0;
        const NET_CSQC_ENTCS: f32 = 1.0;
        const EF_FULLBRIGHT: i32 = 512;
        let me = env.global(0);
        let to = args[0][0];
        env.call(F_BYTE, &[arg(MSG_ENTITY), arg(NET_CSQC_ENTCS)])?;
        let mut sf = bitand(f32::from_bits(args[1][0]), 31);
        let o = env.field(me, OWNER)?;
        if bitand(env.field_float(me, EFFECTS)?, EF_FULLBRIGHT) != 0.0 {
            sf = bitor(sf, 64);
        }
        if env.global_true(1) && env.field_float(o, TEAM)? == env.field_float(to, TEAM)? {
            sf = bitor(sf, 160);
        }
        if bitand(sf, 128) == 0.0 && Vm::truth(env.call(F_CAN_SEE, &[ent(to), ent(o)])?[0]) {
            sf = bitor(sf, 128);
        }
        let me = env.global(0);
        env.call(F_BYTE, &[arg(MSG_ENTITY), arg(sf)])?;
        let short = |env: &mut RuleEnv, v: f32| env.call(F_SHORT, &[arg(MSG_ENTITY), arg(v)]).map(|_| ());
        if bitand(sf, 1) != 0.0 {
            let n = env.call(F_NUM, &[ent(o)])?;
            env.call(F_BYTE, &[arg(MSG_ENTITY), n])?;
            let enemy = env.field(me, ENEMY)?;
            let n = f32::from_bits(env.call(F_NUM, &[ent(enemy)])?[0]);
            short(env, n)?;
        }
        if bitand(sf, 64) != 0.0 {
            if bitand(sf, 2) != 0.0 {
                let origin = env.field_vec(me, ORIGIN)?;
                short(env, origin[0])?;
                let origin = env.field_vec(me, ORIGIN)?;
                short(env, origin[1])?;
            }
            if bitand(sf, 4) != 0.0 {
                let origin = env.field_vec(me, ORIGIN)?;
                short(env, origin[2])?;
                let angles = env.field_vec(me, ANGLES)?;
                short(env, angles[1])?;
            }
        }
        if bitand(sf, 8) != 0.0 {
            let view = env.field_vec(me, VIEW_OFS)?;
            short(env, view[2])?;
        }
        if bitand(sf, 128) != 0.0 && bitand(sf, 16) != 0.0 {
            let health = net_bound_to_byte(env.field_float(me, HEALTH)?);
            env.call(F_BYTE, &[arg(MSG_ENTITY), arg(health)])?;
            let armor = net_bound_to_byte(env.field_float(me, ARMORVALUE)?);
            env.call(F_BYTE, &[arg(MSG_ENTITY), arg(armor)])?;
        }
        Ok(float(1.0))
    }),
};

/// `player_body_copy` (`server/player/body.qc`): body `body_to` made
/// like `body_from`: its models by distance, scale, colours (the colour
/// map reset), origin, player model (a kept copy with
/// `realloc_playermodel`, else moved over and emptied on `body_from`),
/// model, and its torso and exterior gun entities (spawned with the
/// torso's customizer, or removed, as `body_from` has them; the
/// exterior one tagged to the torso). Switched by `sv_rust_body`.
pub(super) const PLAYER_BODY_COPY: Rule = Rule {
    function: "player_body_copy",
    cvar: "sv_rust_body",
    code: 0x09c918fdaecee04c,
    parms: &[1, 1, 1],
    returns: 0,
    fields: &[
        "modelindex_lod0",
        "modelindex_lod1",
        "modelindex_lod2",
        "scale",
        "usecolormod",
        "colormap",
        "origin",
        "playermodel",
        "model",
        "weaponentity",
        "exteriorweaponentity",
        "owner",
        "customizeentityforclient",
        "tag_entity",
        "tag_index",
    ],
    globals: &[],
    calls: &["setorigin", "str_unzone_ifneeded", "str_zone_ifneeded", "setmodel", "spawn", "player_body_torso_customize", "remove"],
    strings: &[""],
    run: RuleRun::Acts(|env, args| {
        const COLORMAP: usize = 5;
        const ORIGIN: usize = 6;
        const PLAYERMODEL: usize = 7;
        const MODEL: usize = 8;
        const WEAPONENTITY: usize = 9;
        const EXTERIOR: usize = 10;
        const OWNER: usize = 11;
        const CUSTOMIZE: usize = 12;
        const TAG_ENTITY: usize = 13;
        const TAG_INDEX: usize = 14;
        const F_SETORIGIN: usize = 0;
        const F_UNZONE: usize = 1;
        const F_ZONE: usize = 2;
        const F_SETMODEL: usize = 3;
        const F_SPAWN: usize = 4;
        const F_TORSO_CUSTOMIZE: usize = 5;
        const F_REMOVE: usize = 6;
        let (to, from) = (args[0][0], args[1][0]);
        for k in 0..5 {
            env.set_field(to, k, env.field(from, k)?)?;
        }
        env.set_field_float(to, COLORMAP, 0.0)?;
        let origin = env.field_vector(from, ORIGIN)?;
        env.call(F_SETORIGIN, &[ent(to), origin])?;
        if Vm::truth(args[2][0]) {
            let old = env.field(to, PLAYERMODEL)?;
            env.call(F_UNZONE, &[[old, 0, 0]])?;
            let model = env.field(from, PLAYERMODEL)?;
            let kept = env.call(F_ZONE, &[[model, 0, 0]])?[0];
            env.set_field(to, PLAYERMODEL, kept)?;
        } else {
            env.set_field(to, PLAYERMODEL, env.field(from, PLAYERMODEL)?)?;
            let empty = env.string(0)[0];
            env.set_field(from, PLAYERMODEL, empty)?;
        }
        let model = env.field(from, MODEL)?;
        env.call(F_SETMODEL, &[ent(to), [model, 0, 0]])?;
        // A gun entity of `to` like `from`'s, spawned when missing.
        let ensure = |env: &mut RuleEnv, k: usize| -> anyhow::Result<()> {
            if env.field(to, k)? == 0 {
                let e = env.call(F_SPAWN, &[])?[0];
                env.set_field(to, k, e)?;
                let e = env.field(to, k)?;
                env.set_field(e, OWNER, env.field(to, OWNER)?)?;
                let e = env.field(to, k)?;
                env.set_field(e, CUSTOMIZE, env.function(F_TORSO_CUSTOMIZE))?;
            }
            Ok(())
        };
        let drop = |env: &mut RuleEnv, k: usize| -> anyhow::Result<()> {
            let e = env.field(to, k)?;
            if e != 0 {
                env.call(F_REMOVE, &[ent(e)])?;
                env.set_field(to, k, 0)?;
            }
            Ok(())
        };
        if env.field(from, WEAPONENTITY)? != 0 {
            ensure(env, WEAPONENTITY)?;
            let (gun, model) = (env.field(to, WEAPONENTITY)?, env.field(env.field(from, WEAPONENTITY)?, MODEL)?);
            env.call(F_SETMODEL, &[ent(gun), [model, 0, 0]])?;
            let gun = env.field(to, WEAPONENTITY)?;
            env.set_field(gun, TAG_ENTITY, to)?;
            let gun = env.field(to, WEAPONENTITY)?;
            env.set_field(gun, TAG_INDEX, env.field(env.field(from, WEAPONENTITY)?, TAG_INDEX)?)?;
        } else {
            drop(env, WEAPONENTITY)?;
        }
        if env.field(from, EXTERIOR)? != 0 {
            ensure(env, EXTERIOR)?;
            let (gun, model) = (env.field(to, EXTERIOR)?, env.field(env.field(from, EXTERIOR)?, MODEL)?);
            env.call(F_SETMODEL, &[ent(gun), [model, 0, 0]])?;
            let gun = env.field(to, EXTERIOR)?;
            let origin = env.field_vector(env.field(from, EXTERIOR)?, ORIGIN)?;
            env.call(F_SETORIGIN, &[ent(gun), origin])?;
            let gun = env.field(to, EXTERIOR)?;
            env.set_field(gun, TAG_ENTITY, env.field(to, WEAPONENTITY)?)?;
            let gun = env.field(to, EXTERIOR)?;
            env.set_field(gun, TAG_INDEX, env.field(env.field(from, EXTERIOR)?, TAG_INDEX)?)?;
        } else {
            drop(env, EXTERIOR)?;
        }
        Ok(Some([env.vm.globals[0]; 3]))
    }),
};

/// `player_body_detach` (`server/player/body.qc`): the body of player
/// `self` left behind (a corpse) and returned, `self` given a new one
/// like it (`player_body_spawn`, `player_body_copy`): its fire moved
/// over, the old body's base entity ("body_detached") made the
/// player's double (angles, damage, health, armour, species, solidity,
/// scale, death, sizes; its velocity with `keepvelocity` 1) moving as
/// `_movetype`, the body and its guns removed on a reset. None when
/// `self` has no body. Switched by `sv_rust_body`.
pub(super) const PLAYER_BODY_DETACH: Rule = Rule {
    function: "player_body_detach",
    cvar: "sv_rust_body",
    code: 0x5191ce9f0b05f4b6,
    parms: &[1, 1],
    returns: 1,
    fields: &[
        "body",
        "owner",
        "enemy",
        "iscreature",
        "angles",
        "avelocity",
        "classname",
        "damageforcescale",
        "event_damage",
        "pain_finished",
        "health",
        "armorvalue",
        "armortype",
        "species",
        "movetype",
        "solid",
        "takedamage",
        "scale",
        "deadflag",
        "velocity",
        "oldvelocity",
        "stand_maxs",
        "stand_mins",
        "crouch_maxs",
        "crouch_mins",
        "mins",
        "maxs",
        "reset",
        "weaponentity",
        "exteriorweaponentity",
    ],
    globals: &["self"],
    calls: &["fire_move", "player_body_spawn", "player_body_copy", "setsize", "stdproc_remove"],
    strings: &["body_detached"],
    run: RuleRun::Acts(|env, args| {
        const BODY: usize = 0;
        const OWNER: usize = 1;
        const ENEMY: usize = 2;
        const ISCREATURE: usize = 3;
        const ANGLES: usize = 4;
        const AVELOCITY: usize = 5;
        const CLASSNAME: usize = 6;
        /// `damageforcescale` to `species`, copied from `self`.
        const COPIED: [usize; 7] = [7, 8, 9, 10, 11, 12, 13];
        const MOVETYPE: usize = 14;
        /// `solid` to `deadflag`.
        const COPIED_AFTER: [usize; 4] = [15, 16, 17, 18];
        const VELOCITY: usize = 19;
        const OLDVELOCITY: usize = 20;
        /// `stand_maxs` to `crouch_mins`.
        const SIZES: [usize; 4] = [21, 22, 23, 24];
        const MINS: usize = 25;
        const MAXS: usize = 26;
        const RESET: usize = 27;
        const GUNS: [usize; 2] = [28, 29];
        const F_FIRE_MOVE: usize = 0;
        const F_BODY_SPAWN: usize = 1;
        const F_BODY_COPY: usize = 2;
        const F_SETSIZE: usize = 3;
        const F_REMOVE: usize = 4;
        let me = env.global(0);
        let e = env.field(me, BODY)?;
        if e == 0 {
            return Ok(Some([0, 0, 0]));
        }
        env.call(F_FIRE_MOVE, &[ent(me), ent(e)])?;
        env.call(F_BODY_SPAWN, &[[0; 3]])?;
        let me = env.global(0);
        let new_body = env.field(me, BODY)?;
        env.call(F_BODY_COPY, &[ent(new_body), ent(e), arg(0.0)])?;
        let me = env.global(0);
        let body = env.field(e, BODY)?;
        env.set_field(e, OWNER, body)?;
        env.set_field(body, BODY, e)?;
        env.set_field(body, ENEMY, me)?;
        env.set_field(body, ISCREATURE, env.field(me, ISCREATURE)?)?;
        for k in [ANGLES, AVELOCITY] {
            let v = env.field_vector(me, k)?;
            env.set_field_vec(body, k, v.map(f32::from_bits))?;
        }
        let class = env.string(0)[0];
        env.set_field(body, CLASSNAME, class)?;
        for k in COPIED {
            env.set_field(body, k, env.field(me, k)?)?;
        }
        env.set_field(body, MOVETYPE, args[1][0])?;
        for k in COPIED_AFTER {
            env.set_field(body, k, env.field(me, k)?)?;
        }
        if f32::from_bits(args[0][0]) == 1.0 {
            let v = env.field_vector(me, VELOCITY)?;
            env.set_field_vec(body, VELOCITY, v.map(f32::from_bits))?;
        }
        let v = env.field_vector(me, VELOCITY)?;
        env.set_field_vec(body, OLDVELOCITY, v.map(f32::from_bits))?;
        for k in SIZES {
            let v = env.field_vector(me, k)?;
            env.set_field_vec(body, k, v.map(f32::from_bits))?;
        }
        let (mins, maxs) = (env.field_vector(me, MINS)?, env.field_vector(me, MAXS)?);
        env.call(F_SETSIZE, &[ent(body), mins, maxs])?;
        let remove = env.function(F_REMOVE);
        env.set_field(body, RESET, remove)?;
        env.set_field(e, RESET, remove)?;
        for k in GUNS {
            let gun = env.field(e, k)?;
            if gun != 0 {
                env.set_field(gun, OWNER, body)?;
                let gun = env.field(e, k)?;
                env.set_field(gun, RESET, remove)?;
            }
        }
        Ok(Some([e, 0, 0]))
    }),
};

/// `player_impulse` (`server/player.qc`): player `self`'s impulse
/// handled once (nothing once the map is over, dropped while paused):
/// 1 to 9 weapon groups, 10 to 20 the next, last, previous, best,
/// group-cycled, thrown (unless a mode handles it) or reloaded weapon,
/// 200 to 229 the weapon priority cycles, 230 to 253 a weapon by
/// number, 30 to 49 the waypoint markers. A dead player keeps its
/// weapon impulse for the next frame. Switched by
/// `sv_rust_player_impulse`.
pub(super) const PLAYER_IMPULSE: Rule = Rule {
    function: "player_impulse",
    cvar: "sv_rust_player_impulse",
    code: 0x536d63ea965ffe03,
    parms: &[],
    returns: 0,
    fields: &["impulse", "deadflag", "cnt", "velocity"],
    globals: &["self", "map_finished", "timeout_status", "DEAD_NO", "v_forward"],
    calls: &[
        "weapon_next_on_impulse",
        "weapon_next",
        "weapon_switch",
        "weapon_previous",
        "weapon_best",
        "plugin_chain_weapon_throw_handle",
        "weapon_calculate_projectile_velocity",
        "weapon_throw",
        "weapon_reload",
        "math_mod",
        "cvar_cl_weaponpriorities##GETFP",
        "weapon_cycle",
        "marker_impulse",
    ],
    strings: &[],
    run: RuleRun::Acts(|env, _| {
        const IMPULSE: usize = 0;
        const DEADFLAG: usize = 1;
        const CNT: usize = 2;
        const VELOCITY: usize = 3;
        const G_SELF: usize = 0;
        const G_FINISHED: usize = 1;
        const G_TIMEOUT: usize = 2;
        const G_DEAD_NO: usize = 3;
        const G_FORWARD: usize = 4;
        const F_NEXT_ON_IMPULSE: usize = 0;
        const F_NEXT: usize = 1;
        const F_SWITCH: usize = 2;
        const F_PREVIOUS: usize = 3;
        const F_BEST: usize = 4;
        const F_THROW_HANDLE: usize = 5;
        const F_THROW_VELOCITY: usize = 6;
        const F_THROW: usize = 7;
        const F_RELOAD: usize = 8;
        const F_MOD: usize = 9;
        const F_PRIORITIES: usize = 10;
        const F_CYCLE: usize = 11;
        const F_MARKER: usize = 12;
        /// `WEAPON_FIRST`.
        const WEAPON_FIRST: f32 = 1.0;
        let done = |env: &RuleEnv| Ok(Some([env.vm.globals[0]; 3]));
        let me = env.global(G_SELF);
        let imp = env.field_float(me, IMPULSE)?;
        if imp == 0.0 || env.global_true(G_FINISHED) {
            return done(env);
        }
        env.set_field_float(me, IMPULSE, 0.0)?;
        if env.global_float(G_TIMEOUT) == 2.0 {
            return done(env);
        }
        let alive = |env: &RuleEnv| -> anyhow::Result<bool> {
            let me = env.global(G_SELF);
            Ok(env.field_float(me, DEADFLAG)? == env.global_float(G_DEAD_NO))
        };
        let retry = |env: &mut RuleEnv| -> anyhow::Result<Option<[u32; 3]>> {
            let me = env.global(G_SELF);
            env.set_field_float(me, IMPULSE, imp)?;
            done(env)
        };
        if (1.0..=9.0).contains(&imp) {
            if !alive(env)? {
                return retry(env);
            }
            env.call(F_NEXT_ON_IMPULSE, &[arg(imp)])?;
        } else if (10.0..=20.0).contains(&imp) {
            if !alive(env)? {
                return retry(env);
            }
            // The QuakeC compares the impulse with each case: a fraction
            // matches none.
            match if imp.fract() == 0.0 { imp as i32 } else { 0 } {
                10 => {
                    env.call(F_NEXT, &[arg(0.0)])?;
                }
                11 => {
                    let me = env.global(G_SELF);
                    let cnt = env.field(me, CNT)?;
                    env.call(F_SWITCH, &[[cnt, 0, 0]])?;
                }
                12 => {
                    env.call(F_PREVIOUS, &[arg(0.0)])?;
                }
                13 => {
                    let me = env.global(G_SELF);
                    let best = env.call(F_BEST, &[ent(me)])?;
                    env.call(F_SWITCH, &[best])?;
                }
                14 => {
                    env.call(F_NEXT_ON_IMPULSE, &[arg(0.0)])?;
                }
                15 => {
                    env.call(F_NEXT, &[arg(2.0)])?;
                }
                16 => {
                    env.call(F_PREVIOUS, &[arg(2.0)])?;
                }
                17 => {
                    if Vm::truth(env.call(F_THROW_HANDLE, &[])?[0]) {
                        return done(env);
                    }
                    let me = env.global(G_SELF);
                    let velocity = env.field_vector(me, VELOCITY)?;
                    let forward = scale(env.global_vec(G_FORWARD), 750.0);
                    let v = env.call(F_THROW_VELOCITY, &[velocity, vec3(forward)])?;
                    env.call(F_THROW, &[v, arg(1.0)])?;
                }
                18 => {
                    env.call(F_NEXT, &[arg(1.0)])?;
                }
                19 => {
                    env.call(F_PREVIOUS, &[arg(1.0)])?;
                }
                20 => {
                    env.call(F_RELOAD, &[])?;
                }
                // 10 to 20 are whole numbers only when the impulse is.
                _ => {}
            }
        } else if (200.0..=229.0).contains(&imp) {
            if !alive(env)? {
                return retry(env);
            }
            let i = f32::from_bits(env.call(F_MOD, &[arg(imp), arg(10.0)])?[0]);
            let m = imp - (210.0 + i);
            let ofs = env.call(F_PRIORITIES, &[arg(i)])?[0];
            let me = env.global(G_SELF);
            let priorities = env.field_by_ofs(me, ofs)?.ok_or_else(|| anyhow::anyhow!("cvar_cl_weaponpriorities past the fields"))?;
            env.call(F_CYCLE, &[[priorities, 0, 0], arg(m)])?;
        } else if (230.0..=253.0).contains(&imp) {
            if !alive(env)? {
                return retry(env);
            }
            env.call(F_SWITCH, &[arg(imp - 230.0 + WEAPON_FIRST)])?;
        } else if (30.0..=49.0).contains(&imp) {
            env.call(F_MARKER, &[arg(imp)])?;
        }
        done(env)
    }),
};

/// `VM_EF_FLAME`: an entity on fire.
const EF_FLAME: i32 = 1024;
/// `FIRE_RM_TICRATE`: the fire's tick with `rm_active`.
const FIRE_RM_TICRATE: f32 = 0.2;

/// `fire_add_damage` (`server/fire.qc`): `d` damage over `t` seconds
/// (at least 0.1) of fire set on `e` by `o` (death type `dt`), a burner
/// entity spawned for it first; a dead player is not set on fire (-1).
/// On a burning entity the fire grows to the most of the two in time and
/// damage per second that the added damage pays for; the owner and death
/// type change when the damage grows by a fifth. Returns the damage
/// added. Switched by `sv_rust_fire`.
pub(super) const FIRE_ADD_DAMAGE: Rule = Rule {
    function: "fire_add_damage",
    cvar: "sv_rust_fire",
    code: 0xf43e47f42deeadeb,
    parms: &[1, 1, 1, 1, 1],
    returns: 1,
    fields: &[
        "classname",
        "deadflag",
        "fire_burner",
        "think",
        "nextthink",
        "owner",
        "fire_endtime",
        "fire_damagepersec",
        "fire_deathtype",
        "fire_owner",
        "fire_hitsound",
    ],
    globals: &["time", "rm_active"],
    calls: &["spawn", "fire_burner_think", "fire_is_burning"],
    strings: &["fireburner"],
    run: RuleRun::Acts(|env, args| {
        use super::qdiv;
        const CLASSNAME: usize = 0;
        const DEADFLAG: usize = 1;
        const BURNER: usize = 2;
        const THINK: usize = 3;
        const NEXTTHINK: usize = 4;
        const OWNER: usize = 5;
        const ENDTIME: usize = 6;
        const DPS: usize = 7;
        const DEATHTYPE: usize = 8;
        const FIRE_OWNER: usize = 9;
        const HITSOUND: usize = 10;
        let (e, o) = (args[0][0], args[1][0]);
        let (d, t, dt) = (f32::from_bits(args[2][0]), f32::from_bits(args[3][0]), args[4][0]);
        if env.field_is(e, CLASSNAME, b"player")? && env.field_true(e, DEADFLAG)? {
            return Ok(float(-1.0));
        }
        if env.field(e, BURNER)? == 0 {
            let burner = env.call(0, &[])?[0];
            env.set_field(e, BURNER, burner)?;
            let burner = env.field(e, BURNER)?;
            env.set_field(burner, CLASSNAME, env.string(0)[0])?;
            let burner = env.field(e, BURNER)?;
            env.set_field(burner, THINK, env.function(1))?;
            let burner = env.field(e, BURNER)?;
            let time = env.global_float(0);
            let at = if env.global_true(1) { time + FIRE_RM_TICRATE } else { time };
            env.set_field_float(burner, NEXTTHINK, at)?;
            let burner = env.field(e, BURNER)?;
            env.set_field(burner, OWNER, e)?;
        }
        let t = max(&[t, 0.1]);
        let dps = qdiv(d, t);
        let time = env.global_float(0);
        if Vm::truth(env.call(2, &[ent(e)])?[0]) {
            let mintime = env.field_float(e, ENDTIME)? - time;
            let maxtime = max(&[mintime, t]);
            let mindps = env.field_float(e, DPS)?;
            let maxdps = max(&[mindps, dps]);
            if !(maxtime > mintime || maxdps > mindps) {
                return Ok(float(0.0));
            }
            let mindamage = mindps * mintime;
            let maxdamage = mindamage + d;
            let (totaltime, totaldamage) = if maxdamage >= maxtime * maxdps {
                (maxtime, maxtime * maxdps)
            } else {
                (rexuiz_game::quakec::min(&[qdiv(maxdamage, mindps), maxtime]), maxdamage)
            };
            env.set_field_float(e, DPS, qdiv(totaldamage, totaltime))?;
            env.set_field_float(e, ENDTIME, time + totaltime)?;
            if totaldamage > 1.2 * mindamage {
                env.set_field(e, DEATHTYPE, dt)?;
                if env.field(e, FIRE_OWNER)? != o {
                    env.set_field(e, FIRE_OWNER, o)?;
                    env.set_field_float(e, HITSOUND, 0.0)?;
                }
            }
            return Ok(float(max(&[0.0, totaldamage - mindamage])));
        }
        env.set_field_float(e, DPS, dps)?;
        env.set_field_float(e, ENDTIME, time + t)?;
        env.set_field(e, DEATHTYPE, dt)?;
        env.set_field(e, FIRE_OWNER, o)?;
        env.set_field_float(e, HITSOUND, 0.0)?;
        Ok(Some([args[2][0], 0, 0]))
    }),
};

/// `fire_apply_damage` (`server/fire.qc`): a frame's (0.2 s with
/// `rm_active`) fire damage dealt to burning `e` by the fire's owner
/// (water but lava puts it out), the owner's hit sound kept once the
/// fire has hit; then, unless `e` is independent, the fire spread to
/// each living, dependent player touching it (`g_balance_firetransfer_*`
/// parts of its time and damage). The loop runs on the global `other`,
/// as the QuakeC's. Switched by `sv_rust_fire`.
pub(super) const FIRE_APPLY_DAMAGE: Rule = Rule {
    function: "fire_apply_damage",
    cvar: "sv_rust_fire",
    code: 0xabb69f8fde5b89f5,
    parms: &[1],
    returns: 0,
    fields: &[
        "waterlevel",
        "watertype",
        "fire_endtime",
        "fire_damagepersec",
        "fire_owner",
        "hitsound",
        "typehitsound",
        "fire_deathtype",
        "origin",
        "fire_hitsound",
        "clipgroup",
        "flags",
        "classname",
        "deadflag",
        "absmin",
        "absmax",
    ],
    globals: &[
        "time",
        "rm_active",
        "frametime",
        "other",
        "client_max_count",
        "DEAD_NO",
        "g_balance_firetransfer_time",
        "g_balance_firetransfer_damage",
        "DEATH_FIRE",
    ],
    calls: &["fire_is_burning", "damage", "nextent", "vm_num_for_edict", "math_boxes_overlap", "fire_add_damage"],
    strings: &[],
    run: RuleRun::Acts(|env, args| {
        const WATERLEVEL: usize = 0;
        const WATERTYPE: usize = 1;
        const ENDTIME: usize = 2;
        const DPS: usize = 3;
        const FIRE_OWNER: usize = 4;
        const HITSOUND: usize = 5;
        const TYPEHITSOUND: usize = 6;
        const DEATHTYPE: usize = 7;
        const ORIGIN: usize = 8;
        const FIRE_HITSOUND: usize = 9;
        const CLIPGROUP: usize = 10;
        const FLAGS: usize = 11;
        const CLASSNAME: usize = 12;
        const DEADFLAG: usize = 13;
        const ABSMIN: usize = 14;
        const ABSMAX: usize = 15;
        const G_TIME: usize = 0;
        const G_RM: usize = 1;
        const G_FRAMETIME: usize = 2;
        const G_OTHER: usize = 3;
        const G_MAX: usize = 4;
        const G_DEAD_NO: usize = 5;
        const G_TRANSFER_TIME: usize = 6;
        const G_TRANSFER_DAMAGE: usize = 7;
        const G_DEATH_FIRE: usize = 8;
        const F_BURNING: usize = 0;
        const F_DAMAGE: usize = 1;
        const F_NEXT: usize = 2;
        const F_NUM: usize = 3;
        const F_OVERLAP: usize = 4;
        const F_ADD: usize = 5;
        /// `CONTENT_LAVA`, the independent players' clip group.
        const CONTENT_LAVA: f32 = -5.0;
        const INDEPENDENT: f32 = 1337.0;
        const FL_CLIENT: i32 = 8;
        let done = |env: &RuleEnv| Ok(Some([env.vm.globals[0]; 3]));
        let e = args[0][0];
        if !Vm::truth(env.call(F_BURNING, &[ent(e)])?[0]) {
            return done(env);
        }
        if env.field_true(e, WATERLEVEL)? && env.field_float(e, WATERTYPE)? != CONTENT_LAVA {
            env.set_field_float(e, ENDTIME, 0.0)?;
            return done(env);
        }
        let left = env.field_float(e, ENDTIME)? - env.global_float(G_TIME);
        let tick = if env.global_true(G_RM) { FIRE_RM_TICRATE } else { env.global_float(G_FRAMETIME) };
        let t = rexuiz_game::quakec::min(&[tick, left]);
        let d = env.field_float(e, DPS)? * t;
        let owner = env.field(e, FIRE_OWNER)?;
        let hi = env.field(owner, HITSOUND)?;
        let owner = env.field(e, FIRE_OWNER)?;
        let ty = env.field(owner, TYPEHITSOUND)?;
        if d != 0.0 {
            let owner = env.field(e, FIRE_OWNER)?;
            let deathtype = env.field(e, DEATHTYPE)?;
            let origin = env.field_vector(e, ORIGIN)?;
            env.call(F_DAMAGE, &[ent(e), ent(e), ent(owner), arg(d), [deathtype, 0, 0], origin, [0; 3]])?;
        }
        if env.field_true(e, FIRE_HITSOUND)? && env.field(e, FIRE_OWNER)? != 0 {
            let owner = env.field(e, FIRE_OWNER)?;
            env.set_field(owner, HITSOUND, hi)?;
            let owner = env.field(e, FIRE_OWNER)?;
            env.set_field(owner, TYPEHITSOUND, ty)?;
        }
        env.set_field_float(e, FIRE_HITSOUND, 1.0)?;
        if env.field_float(e, CLIPGROUP)? == INDEPENDENT {
            return done(env);
        }
        env.set_global(G_OTHER, 0);
        loop {
            let other = env.call(F_NEXT, &[ent(env.global(G_OTHER))])?[0];
            env.set_global(G_OTHER, other);
            if other == 0 || !(f32::from_bits(env.call(F_NUM, &[ent(other)])?[0]) <= env.global_float(G_MAX)) {
                break;
            }
            if bitand(env.field_float(other, FLAGS)?, FL_CLIENT) == 0.0
                || !env.field_is(other, CLASSNAME, b"player")?
                || e == other
                || env.field_float(other, DEADFLAG)? != env.global_float(G_DEAD_NO)
                || env.field_float(other, CLIPGROUP)? == INDEPENDENT
            {
                continue;
            }
            let (amin, amax) = (env.field_vector(e, ABSMIN)?, env.field_vector(e, ABSMAX)?);
            let (bmin, bmax) = (env.field_vector(other, ABSMIN)?, env.field_vector(other, ABSMAX)?);
            if !Vm::truth(env.call(F_OVERLAP, &[amin, amax, bmin, bmax])?[0]) {
                continue;
            }
            let t = env.global_float(G_TRANSFER_TIME) * (env.field_float(e, ENDTIME)? - env.global_float(G_TIME));
            let d = env.global_float(G_TRANSFER_DAMAGE) * env.field_float(e, DPS)? * t;
            let other = env.global(G_OTHER);
            let deathtype = env.global(G_DEATH_FIRE);
            env.call(F_ADD, &[ent(other), ent(e), arg(d), arg(t), [deathtype, 0, 0]])?;
        }
        done(env)
    }),
};

/// `fire_burner_think` (`server/fire.qc`): a fire's burner entity, each
/// frame (0.2 s with `rm_active`): removed with its owner or when no
/// longer its owner's; when the fire is out, the owner's flame effect
/// and burner cleared first; else the flame shown (players' is done in
/// their frame) and the damage applied. Switched by `sv_rust_fire`.
pub(super) const FIRE_BURNER_THINK: Rule = Rule {
    function: "fire_burner_think",
    cvar: "sv_rust_fire",
    code: 0x9f0466f4319f4790,
    parms: &[],
    returns: 0,
    fields: &["owner", "fire_burner", "classname", "effects", "nextthink"],
    globals: &["self", "rm_active", "time"],
    calls: &["wasfreed", "remove", "fire_is_burning", "fire_apply_effect", "fire_apply_damage"],
    strings: &[],
    run: RuleRun::Acts(|env, _| {
        const OWNER: usize = 0;
        const BURNER: usize = 1;
        const CLASSNAME: usize = 2;
        const EFFECTS: usize = 3;
        const NEXTTHINK: usize = 4;
        let done = |env: &RuleEnv| Ok(Some([env.vm.globals[0]; 3]));
        let me = env.global(0);
        let owner = env.field(me, OWNER)?;
        let freed = Vm::truth(env.call(0, &[ent(owner)])?[0]);
        let me = env.global(0);
        if freed || env.field(env.field(me, OWNER)?, BURNER)? != me {
            env.call(1, &[ent(me)])?;
            return done(env);
        }
        let owner = env.field(me, OWNER)?;
        if !Vm::truth(env.call(2, &[ent(owner)])?[0]) {
            let me = env.global(0);
            let owner = env.field(me, OWNER)?;
            if env.field(owner, BURNER)? == me {
                let effects = env.field_float(owner, EFFECTS)?;
                env.set_field_float(owner, EFFECTS, bitand(effects, !EF_FLAME))?;
                let owner = env.field(me, OWNER)?;
                env.set_field(owner, BURNER, 0)?;
            }
            env.call(1, &[ent(me)])?;
            return done(env);
        }
        let me = env.global(0);
        let owner = env.field(me, OWNER)?;
        if !env.field_is(owner, CLASSNAME, b"player")? {
            env.call(3, &[ent(owner)])?;
        }
        let me = env.global(0);
        let owner = env.field(me, OWNER)?;
        env.call(4, &[ent(owner)])?;
        let me = env.global(0);
        let time = env.global_float(2);
        let at = if env.global_true(1) { time + FIRE_RM_TICRATE } else { time };
        env.set_field_float(me, NEXTTHINK, at)?;
        done(env)
    }),
};

/// `fire_move` (`server/fire.qc`): the fire left on `from` moved to `to`
/// (`fire_add_damage` of what remains, death by fire) and put out on
/// `from` (-1). Switched by `sv_rust_fire`.
pub(super) const FIRE_MOVE: Rule = Rule {
    function: "fire_move",
    cvar: "sv_rust_fire",
    code: 0xb8310adc237050f2,
    parms: &[1, 1],
    returns: 0,
    fields: &["fire_endtime", "fire_owner", "fire_damagepersec"],
    globals: &["time", "DEATH_FIRE"],
    calls: &["fire_add_damage"],
    strings: &[],
    run: RuleRun::Acts(|env, args| {
        let (from, to) = (args[0][0], args[1][0]);
        let t = env.field_float(from, 0)? - env.global_float(0);
        if t > 0.0 {
            let owner = env.field(from, 1)?;
            let d = env.field_float(from, 2)? * t;
            let deathtype = env.global(1);
            env.call(0, &[ent(to), ent(owner), arg(d), arg(t), [deathtype, 0, 0]])?;
            env.set_field_float(from, 0, -1.0)?;
        }
        Ok(Some([env.vm.globals[0]; 3]))
    }),
};

/// `player_corpse_think` (`server/player/player.qc`): a corpse's frame:
/// its death animation played (and its gun's) up to the dead frame; once
/// still and past its fade time it dissolves (particles at its centre):
/// a detached body is removed with its guns and base, a player's own
/// body through `player_body_remove`, `self` left as world. Switched by
/// `sv_rust_body`.
pub(super) const PLAYER_CORPSE_THINK: Rule = Rule {
    function: "player_corpse_think",
    cvar: "sv_rust_body",
    code: 0x615ae8a1b2992171,
    parms: &[],
    returns: 0,
    fields: &[
        "frame",
        "dead_frame",
        "weaponentity",
        "animstate_endtime",
        "nextthink",
        "fade_time",
        "owner",
        "body",
        "origin",
        "mins",
        "maxs",
        "exteriorweaponentity",
    ],
    globals: &["self", "time"],
    calls: &["anim_update", "particleeffectnum", "pointparticles", "remove", "player_body_remove"],
    strings: &["morphed_damage_dissolve"],
    run: RuleRun::Acts(|env, _| {
        use rexuiz_game::quakec::add;
        const FRAME: usize = 0;
        const DEAD_FRAME: usize = 1;
        const WEAPONENTITY: usize = 2;
        const ANIM_END: usize = 3;
        const NEXTTHINK: usize = 4;
        const FADE_TIME: usize = 5;
        const OWNER: usize = 6;
        const BODY: usize = 7;
        const ORIGIN: usize = 8;
        const MINS: usize = 9;
        const MAXS: usize = 10;
        const EXTERIOR: usize = 11;
        const F_ANIM_UPDATE: usize = 0;
        const F_EFFECT_NUM: usize = 1;
        const F_PARTICLES: usize = 2;
        const F_REMOVE: usize = 3;
        const F_BODY_REMOVE: usize = 4;
        let me = env.global(0);
        let time = env.global_float(1);
        if env.field_float(me, FRAME)? != env.field_float(me, DEAD_FRAME)? {
            env.call(F_ANIM_UPDATE, &[ent(me)])?;
            let me = env.global(0);
            let gun = env.field(me, WEAPONENTITY)?;
            if gun != 0 {
                env.call(F_ANIM_UPDATE, &[ent(gun)])?;
            }
            let me = env.global(0);
            if env.global_float(1) >= env.field_float(me, ANIM_END)? {
                env.set_field(me, FRAME, env.field(me, DEAD_FRAME)?)?;
                let gun = env.field(me, WEAPONENTITY)?;
                if gun != 0 {
                    env.set_field(gun, FRAME, env.field(me, DEAD_FRAME)?)?;
                }
            }
        } else if time >= env.field_float(me, FADE_TIME)? {
            // The dissolve particles at the centre of `e`.
            let dissolve = |env: &mut RuleEnv, e: u32| -> anyhow::Result<()> {
                let name = env.string(0);
                let effect = env.call(F_EFFECT_NUM, &[name])?;
                let (origin, mins, maxs) = (env.field_vec(e, ORIGIN)?, env.field_vec(e, MINS)?, env.field_vec(e, MAXS)?);
                let at = add(origin, scale(add(mins, maxs), 0.5));
                env.call(F_PARTICLES, &[effect, vec3(at), [0; 3], arg(1.0)])?;
                Ok(())
            };
            if env.field(me, OWNER)? == env.field(me, BODY)? {
                let body = env.field(me, BODY)?;
                dissolve(env, body)?;
                let me = env.global(0);
                for k in [WEAPONENTITY, EXTERIOR] {
                    let gun = env.field(me, k)?;
                    if gun != 0 {
                        env.call(F_REMOVE, &[ent(gun)])?;
                    }
                }
                let body = env.field(me, BODY)?;
                env.call(F_REMOVE, &[ent(body)])?;
                env.call(F_REMOVE, &[ent(me)])?;
            } else {
                let owner = env.field(me, OWNER)?;
                dissolve(env, owner)?;
                let me = env.global(0);
                let owner = env.field(me, OWNER)?;
                env.set_global(0, owner);
                env.call(F_BODY_REMOVE, &[])?;
                env.set_global(0, 0);
            }
            return Ok(Some([env.vm.globals[0]; 3]));
        }
        let me = env.global(0);
        env.set_field_float(me, NEXTTHINK, env.global_float(1))?;
        Ok(Some([env.vm.globals[0]; 3]))
    }),
};

/// `player_dmg_inflictor_setup` (`server/player.qc`): with the damage
/// screen effects (`g_player_damage_screen_effects` or the client's
/// flag), a real player `self` gets its own damage inflictor entity
/// when it lacks one (a spectator's copy is not its own), a bot none;
/// without them, its own inflictor of another class is removed and the
/// field cleared. Switched by `sv_rust_player_setup`.
pub(super) const PLAYER_DMG_INFLICTOR_SETUP: Rule = Rule {
    function: "player_dmg_inflictor_setup",
    cvar: "sv_rust_player_setup",
    code: 0x80c7a971f853b20b,
    parms: &[],
    returns: 0,
    fields: &["client_flags", "dmg_inflictor", "classname", "owner"],
    globals: &["self", "g_player_damage_screen_effects"],
    calls: &["wasfreed", "clienttype", "spawn", "remove"],
    strings: &["dmg_inflictor"],
    run: RuleRun::Acts(|env, _| {
        const CLIENT_FLAGS: usize = 0;
        const INFLICTOR: usize = 1;
        const CLASSNAME: usize = 2;
        const OWNER: usize = 3;
        const F_WASFREED: usize = 0;
        const F_CLIENTTYPE: usize = 1;
        const F_SPAWN: usize = 2;
        const F_REMOVE: usize = 3;
        /// `CLIENT_FLAG_SCREENDAMAGE`, `CLIENTTYPE_REAL`.
        const CLIENT_FLAG_SCREENDAMAGE: i32 = 4;
        const CLIENTTYPE_REAL: f32 = 1.0;
        let me = env.global(0);
        let wanted = env.global_true(1) || bitand(env.field_float(me, CLIENT_FLAGS)?, CLIENT_FLAG_SCREENDAMAGE) != 0.0;
        let inflictor = env.field(me, INFLICTOR)?;
        if wanted {
            let missing = inflictor == 0
                || !env.field_is(inflictor, 2, b"dmg_inflictor")?
                || env.field(inflictor, OWNER)? != me
                || Vm::truth(env.call(F_WASFREED, &[ent(inflictor)])?[0]);
            if missing {
                let me = env.global(0);
                if f32::from_bits(env.call(F_CLIENTTYPE, &[ent(me)])?[0]) == CLIENTTYPE_REAL {
                    let me = env.global(0);
                    let e = env.call(F_SPAWN, &[])?[0];
                    env.set_field(me, INFLICTOR, e)?;
                    let e = env.field(me, INFLICTOR)?;
                    env.set_field(e, CLASSNAME, env.string(0)[0])?;
                    let e = env.field(me, INFLICTOR)?;
                    env.set_field(e, OWNER, me)?;
                } else {
                    let me = env.global(0);
                    env.set_field(me, INFLICTOR, 0)?;
                }
            }
        } else if inflictor != 0 {
            let remove = env.field(inflictor, OWNER)? == me
                && !Vm::truth(env.call(F_WASFREED, &[ent(inflictor)])?[0])
                && !env.field_is(env.field(env.global(0), INFLICTOR)?, CLASSNAME, b"dmg_inflictor")?;
            let me = env.global(0);
            if remove {
                let e = env.field(me, INFLICTOR)?;
                env.call(F_REMOVE, &[ent(e)])?;
            }
            let me = env.global(0);
            env.set_field(me, INFLICTOR, 0)?;
        }
        Ok(Some([env.vm.globals[0]; 3]))
    }),
};

/// `player_dmg_inflictor_fix` (`server/player.qc`): every damage
/// inflictor that its owner no longer has removed (with a print; the
/// QuakeC's loop skips the first one found), then each player whose
/// inflictor is not its own given a new one. Switched by
/// `sv_rust_player_setup`.
pub(super) const PLAYER_DMG_INFLICTOR_FIX: Rule = Rule {
    function: "player_dmg_inflictor_fix",
    cvar: "sv_rust_player_setup",
    code: 0x094d7e734387693d,
    parms: &[],
    returns: 0,
    fields: &["classname", "owner", "dmg_inflictor", "flags"],
    globals: &["client_max_count"],
    calls: &["find", "print", "remove", "nextent", "vm_num_for_edict", "wasfreed", "spawn"],
    strings: &["dmg_inflictor", "wrong dmg_inflictor removed\n"],
    run: RuleRun::Acts(|env, _| {
        const CLASSNAME: usize = 0;
        const OWNER: usize = 1;
        const INFLICTOR: usize = 2;
        const FLAGS: usize = 3;
        const F_FIND: usize = 0;
        const F_PRINT: usize = 1;
        const F_REMOVE: usize = 2;
        const F_NEXT: usize = 3;
        const F_NUM: usize = 4;
        const F_WASFREED: usize = 5;
        const F_SPAWN: usize = 6;
        const FL_CLIENT: i32 = 8;
        let class = [env.field_ofs(CLASSNAME), 0, 0];
        let name = env.string(0);
        let mut e = env.call(F_FIND, &[[0; 3], class, name])?[0];
        loop {
            e = env.call(F_FIND, &[ent(e), class, name])?[0];
            if e == 0 {
                break;
            }
            if env.field(env.field(e, OWNER)?, INFLICTOR)? != e {
                let text = env.string(1);
                env.call(F_PRINT, &[text])?;
                env.call(F_REMOVE, &[ent(e)])?;
            }
        }
        let mut e = 0;
        loop {
            e = env.call(F_NEXT, &[ent(e)])?[0];
            if e == 0 || !(f32::from_bits(env.call(F_NUM, &[ent(e)])?[0]) <= env.global_float(0)) {
                break;
            }
            if bitand(env.field_float(e, FLAGS)?, FL_CLIENT) == 0.0 || !env.field_is(e, CLASSNAME, b"player")? {
                continue;
            }
            let inflictor = env.field(e, INFLICTOR)?;
            if inflictor == 0 {
                continue;
            }
            let wrong = !env.field_is(inflictor, CLASSNAME, b"dmg_inflictor")?
                || env.field(inflictor, OWNER)? != e
                || Vm::truth(env.call(F_WASFREED, &[ent(inflictor)])?[0]);
            if wrong {
                let new = env.call(F_SPAWN, &[])?[0];
                env.set_field(e, INFLICTOR, new)?;
                let new = env.field(e, INFLICTOR)?;
                env.set_field(new, CLASSNAME, env.string(0)[0])?;
                let new = env.field(e, INFLICTOR)?;
                env.set_field(new, OWNER, e)?;
            }
        }
        Ok(Some([env.vm.globals[0]; 3]))
    }),
};

/// `spectator_impulse` (`server/spectator.qc`): an observer's fly speed
/// from impulses up to 19: 10, 15 and 18 half a step faster, 12, 16 and
/// 19 half a step slower (both kept in 1..5), 11 back to 1, and 1 to 9
/// (fractions included) set to 1 + (impulse - 1) / 2. Switched by
/// `sv_rust_spectator`.
pub(super) const SPECTATOR_IMPULSE: Rule = Rule {
    function: "spectator_impulse",
    cvar: "sv_rust_spectator",
    code: 0xbb21fffa5b521cdb,
    parms: &[],
    returns: 0,
    fields: &["impulse", "spectatorspeed"],
    globals: &["self"],
    calls: &[],
    strings: &[],
    run: RuleRun::Acts(|env, _| {
        let me = env.global(0);
        let imp = env.field_float(me, 0)?;
        if imp != 0.0 && imp <= 19.0 {
            let speed = env.field_float(me, 1)?;
            let new = if imp == 10.0 || imp == 15.0 || imp == 18.0 {
                Some(bound(1.0, speed + 0.5, 5.0))
            } else if imp == 11.0 {
                Some(1.0)
            } else if imp == 12.0 || imp == 16.0 || imp == 19.0 {
                Some(bound(1.0, speed - 0.5, 5.0))
            } else if (1.0..=9.0).contains(&imp) {
                Some(1.0 + 0.5 * (imp - 1.0))
            } else {
                None
            };
            if let Some(new) = new {
                env.set_field_float(me, 1, new)?;
            }
        }
        Ok(Some([env.vm.globals[0]; 3]))
    }),
};

/// `spectator_think` (`server/spectator.qc`): an observer's or
/// spectator's frame. Jump without a team marks it to join (it joins
/// when every button is up); fire (pressed anew) spectates the next
/// player, or observes when none; the second fire, outside team games
/// or without a team, observes; else the spectated player is followed
/// (observing when it is gone). A changed spectated player is passed to
/// the modes (`plugin_spectator_init`); `delay` keeps the fire button.
/// Switched by `sv_rust_spectator`.
pub(super) const SPECTATOR_THINK: Rule = Rule {
    function: "spectator_think",
    cvar: "sv_rust_spectator",
    code: 0x155b83077c03f6ee,
    parms: &[],
    returns: 0,
    fields: &["enemy", "button2", "team", "flags", "button0", "delay", "button3"],
    globals: &["self", "team_teams"],
    calls: &["plugin_spectator_init", "spectator_to_player", "spectator_spectate_next", "spectator_observer_spawn", "spectator_update"],
    strings: &[],
    run: RuleRun::Acts(|env, _| {
        const ENEMY: usize = 0;
        const JUMP: usize = 1;
        const TEAM: usize = 2;
        const FLAGS: usize = 3;
        const ATCK: usize = 4;
        const DELAY: usize = 5;
        const ATCK2: usize = 6;
        const F_PLUGIN: usize = 0;
        const F_TO_PLAYER: usize = 1;
        const F_NEXT: usize = 2;
        const F_OBSERVE: usize = 3;
        const F_UPDATE: usize = 4;
        let me = env.global(0);
        let old_enemy = env.field(me, ENEMY)?;
        if env.field_true(me, JUMP)? && env.field_float(me, TEAM)? <= 0.0 {
            let flags = env.field_float(me, FLAGS)?;
            env.set_field_float(me, FLAGS, bitor(flags, FLAG_SPAWNING))?;
        } else if env.field_true(me, ATCK)? && !env.field_true(me, DELAY)? {
            if f32::from_bits(env.call(F_NEXT, &[])?[0]) != 1.0 {
                env.call(F_OBSERVE, &[arg(0.0)])?;
            }
        } else if env.field_true(me, ATCK2)? && (!env.global_true(1) || env.field_float(me, TEAM)? <= 0.0) {
            env.call(F_OBSERVE, &[arg(0.0)])?;
        } else if !Vm::truth(env.call(F_UPDATE, &[])?[0]) {
            env.call(F_OBSERVE, &[arg(0.0)])?;
        }
        let me = env.global(0);
        if !(env.field_true(me, ATCK)? || env.field_true(me, ATCK2)? || env.field_true(me, JUMP)?)
            && env.field_float(me, TEAM)? <= 0.0
            && bitand(env.field_float(me, FLAGS)?, FLAG_SPAWNING) != 0.0
        {
            let flags = env.field_float(me, FLAGS)?;
            env.set_field_float(me, FLAGS, bitand(flags, !FLAG_SPAWNING))?;
            env.call(F_TO_PLAYER, &[])?;
            return Ok(Some([env.vm.globals[0]; 3]));
        }
        let me = env.global(0);
        if env.field(me, ENEMY)? != old_enemy {
            env.call(F_PLUGIN, &[])?;
        }
        let me = env.global(0);
        env.set_field(me, DELAY, env.field(me, ATCK)?)?;
        Ok(Some([env.vm.globals[0]; 3]))
    }),
};

/// `team_teams_count` (`server/team.qc`): each client but `ignore`
/// counted in the `team1` to `team4` of its team, if that team is open
/// (0 or more): 1 each, or by rank with `g_balance_teams_use_rank` (1 +
/// (rank / 1000 - 1) * `g_balance_teams_use_rank_compress`); bots
/// always 1 and also counted in `team*_bots`. Switched by
/// `sv_rust_teams`.
pub(super) const TEAM_TEAMS_COUNT: Rule = Rule {
    function: "team_teams_count",
    cvar: "sv_rust_teams",
    code: 0x26a94ec52db1f64a,
    parms: &[1],
    returns: 0,
    fields: &["flags", "scorekeeper", "rank", "team"],
    globals: &[
        "client_max_count",
        "g_balance_teams_use_rank",
        "rank_available",
        "g_balance_teams_use_rank_compress",
        "COLOR_TEAM1",
        "COLOR_TEAM2",
        "COLOR_TEAM3",
        "COLOR_TEAM4",
        "team1",
        "team2",
        "team3",
        "team4",
        "team1_bots",
        "team2_bots",
        "team3_bots",
        "team4_bots",
    ],
    calls: &["nextent", "vm_num_for_edict", "clienttype"],
    strings: &[],
    run: RuleRun::Acts(|env, args| {
        const FLAGS: usize = 0;
        const SCOREKEEPER: usize = 1;
        const RANK: usize = 2;
        const TEAM: usize = 3;
        const G_COLOR: usize = 4;
        const G_TEAM: usize = 8;
        const G_BOTS: usize = 12;
        const FL_CLIENT: i32 = 8;
        const CLIENTTYPE_BOT: f32 = 2.0;
        let ignore = args[0][0];
        let mut head = 0;
        loop {
            head = env.call(0, &[ent(head)])?[0];
            if head == 0 || !(f32::from_bits(env.call(1, &[ent(head)])?[0]) <= env.global_float(0)) {
                break;
            }
            if bitand(env.field_float(head, FLAGS)?, FL_CLIENT) == 0.0 || head == ignore {
                continue;
            }
            let mut value = if env.global_true(1) && env.global_true(2) {
                let keeper = env.field(head, SCOREKEEPER)?;
                1.0 + (env.field_float(keeper, RANK)? * 0.001 - 1.0) * env.global_float(3)
            } else {
                1.0
            };
            let bvalue = if f32::from_bits(env.call(2, &[ent(head)])?[0]) == CLIENTTYPE_BOT {
                value = 1.0;
                1.0
            } else {
                0.0
            };
            let team = env.field_float(head, TEAM)?;
            if let Some(i) = (0..4).find(|&i| team == env.global_float(G_COLOR + i)) {
                if env.global_float(G_TEAM + i) >= 0.0 {
                    env.set_global_float(G_TEAM + i, env.global_float(G_TEAM + i) + value);
                    env.set_global_float(G_BOTS + i, env.global_float(G_BOTS + i) + bvalue);
                }
            }
        }
        Ok(Some([env.vm.globals[0]; 3]))
    }),
};

/// `timeout_evaluate_timeout` (`server/timeout.qc`): player `self` calls
/// a timeout. Refused (a message to it) in warmup unless
/// `g_warmup_allow_timeout`, while the map restarts, too close to the
/// time limit (`sv_timeout_leadtime` plus a second, when no timeout
/// runs) and without timeout calls left; ignored while one is about to
/// start. Else one call is spent and announced, the timeout's length
/// and lead time read from `sv_timeout_length` and
/// `sv_timeout_leadtime`, and the timeout entity (spawned when none
/// runs) made to think at once. Switched by `sv_rust_timeout`.
pub(super) const TIMEOUT_EVALUATE_TIMEOUT: Rule = Rule {
    function: "timeout_evaluate_timeout",
    cvar: "sv_rust_timeout",
    code: 0x9e0c88735a3cbaca,
    parms: &[],
    returns: 0,
    fields: &["allowedTimeouts", "netname", "think", "nextthink"],
    globals: &[
        "self",
        "warmup_active",
        "g_warmup_allow_timeout",
        "time",
        "map_starttime",
        "timeout_status",
        "timeout_remaining_time",
        "timeout_remaining_leadtime",
        "timeout_initiator",
        "timeout",
    ],
    calls: &["vm_sprint", "cvar", "vm_ftos", "print_all", "spawn", "timeout_handler_think", "sound_play2all"],
    strings: &[
        "\u{1}^1You can not call a timeout in warmup-stage!\n",
        "\u{1}^1You can not call a timeout while the map is being restarted!\n",
        "timelimit",
        "sv_timeout_leadtime",
        "\u{1}^1It is too late to call a timeout now!\n",
        "\u{1}^1You already used all your timeout calls for this map!\n",
        "^2* ^7{1} ^7called a timeout ({2} timeouts left)!",
        "",
        "sv_timeout_length",
        "announcer/robotic/timeoutcalled.wav",
    ],
    run: RuleRun::Acts(|env, _| {
        const ALLOWED: usize = 0;
        const NETNAME: usize = 1;
        const THINK: usize = 2;
        const NEXTTHINK: usize = 3;
        const G_SELF: usize = 0;
        const G_WARMUP: usize = 1;
        const G_WARMUP_ALLOW: usize = 2;
        const G_TIME: usize = 3;
        const G_START: usize = 4;
        const G_STATUS: usize = 5;
        const G_REMAINING: usize = 6;
        const G_LEADTIME: usize = 7;
        const G_INITIATOR: usize = 8;
        const G_TIMEOUT: usize = 9;
        const F_SPRINT: usize = 0;
        const F_CVAR: usize = 1;
        const F_FTOS: usize = 2;
        const F_PRINT_ALL: usize = 3;
        const F_SPAWN: usize = 4;
        const F_HANDLER: usize = 5;
        const F_SOUND: usize = 6;
        /// `PRINT_CHAT`.
        const PRINT_CHAT: f32 = 2.0;
        // `return vm_sprint(...)`: the builtin's return slot is returned.
        let refuse = |env: &mut RuleEnv, k: usize| -> anyhow::Result<Option<[u32; 3]>> {
            let me = env.global(G_SELF);
            let text = env.string(k);
            Ok(Some(env.call(F_SPRINT, &[ent(me), text])?))
        };
        if env.global_true(G_WARMUP) && !env.global_true(G_WARMUP_ALLOW) {
            return refuse(env, 0);
        }
        if env.global_float(G_TIME) < env.global_float(G_START) {
            return refuse(env, 1);
        }
        let status = env.global_float(G_STATUS);
        if status != 2.0 {
            if status == 1.0 {
                return Ok(Some([env.vm.globals[0]; 3]));
            }
            let name = env.string(2);
            let timelimit = f32::from_bits(env.call(F_CVAR, &[name])?[0]);
            if timelimit != 0.0 {
                let name = env.string(3);
                let leadtime = f32::from_bits(env.call(F_CVAR, &[name])?[0]);
                let last = timelimit * 60.0 - leadtime - 1.0;
                if last < env.global_float(G_TIME) - env.global_float(G_START) {
                    return refuse(env, 4);
                }
            }
        }
        let me = env.global(G_SELF);
        if env.field_float(me, ALLOWED)? < 1.0 {
            return refuse(env, 5);
        }
        env.set_field_float(me, ALLOWED, env.field_float(me, ALLOWED)? - 1.0)?;
        let netname = env.field(me, NETNAME)?;
        let left = env.call(F_FTOS, &[[env.field(me, ALLOWED)?, 0, 0]])?;
        let (format, empty) = (env.string(6), env.string(7));
        env.call(F_PRINT_ALL, &[arg(PRINT_CHAT), format, [netname, 0, 0], left, empty])?;
        let name = env.string(8);
        let length = env.call(F_CVAR, &[name])?[0];
        env.set_global(G_REMAINING, length);
        let name = env.string(3);
        let leadtime = env.call(F_CVAR, &[name])?[0];
        env.set_global(G_LEADTIME, leadtime);
        env.set_global(G_INITIATOR, env.global(G_SELF));
        if env.global_float(G_STATUS) == 0.0 {
            env.set_global_float(G_STATUS, 1.0);
            let timeout = env.call(F_SPAWN, &[])?[0];
            env.set_global(G_TIMEOUT, timeout);
            env.set_field(timeout, THINK, env.function(F_HANDLER))?;
        }
        let timeout = env.global(G_TIMEOUT);
        env.set_field_float(timeout, NEXTTHINK, env.global_float(G_TIME))?;
        let sound = env.string(9);
        env.call(F_SOUND, &[sound])?;
        Ok(Some([env.vm.globals[0]; 3]))
    }),
};

/// `spectator_spectate_next` (`server/spectator.qc`): spectator `self`
/// moves to the next player after its current one (`find` order,
/// wrapping once to the start), skipping itself and, in team games for
/// a spectator with a team, the other teams' players; the search runs
/// on the global `other`, as the QuakeC's. The players left and found
/// get their spectator info updated; the camera follows the mode's
/// camera picker. Returns 1 (spectator note resent) when it watches a
/// player, else 0. Switched by `sv_rust_spectator`.
pub(super) const SPECTATOR_SPECTATE_NEXT: Rule = Rule {
    function: "spectator_spectate_next",
    cvar: "sv_rust_spectator",
    code: 0x291ff7d0c3011d38,
    parms: &[],
    returns: 1,
    fields: &["enemy", "classname", "team", "clientcamera", "clientdataent", "SendFlags"],
    globals: &["self", "other", "team_teams", "spectator_camera_adjust_func", "spectator_note"],
    calls: &["find", "player_info_spec_update", "weapon_score_send"],
    strings: &["player"],
    run: RuleRun::Acts(|env, _| {
        const ENEMY: usize = 0;
        const CLASSNAME: usize = 1;
        const TEAM: usize = 2;
        const CAMERA: usize = 3;
        const DATAENT: usize = 4;
        const SENDFLAGS: usize = 5;
        const G_SELF: usize = 0;
        const G_OTHER: usize = 1;
        const G_TEAMS: usize = 2;
        const G_ADJUST: usize = 3;
        const G_NOTE: usize = 4;
        const F_FIND: usize = 0;
        const F_SPEC_UPDATE: usize = 1;
        const F_SCORE_SEND: usize = 2;
        // `other` is skipped: `self`, or another team's player.
        let skipped = |env: &RuleEnv, other: u32| -> anyhow::Result<bool> {
            let me = env.global(G_SELF);
            Ok(other == me
                || (other != 0
                    && env.global_true(G_TEAMS)
                    && env.field_float(me, TEAM)? > 0.0
                    && env.field_float(other, TEAM)? != env.field_float(me, TEAM)?))
        };
        let find = |env: &mut RuleEnv| -> anyhow::Result<()> {
            let class = [env.field_ofs(CLASSNAME), 0, 0];
            let name = env.string(0);
            let other = env.call(F_FIND, &[ent(env.global(G_OTHER)), class, name])?[0];
            env.set_global(G_OTHER, other);
            Ok(())
        };
        let me = env.global(G_SELF);
        env.set_global(G_OTHER, env.field(me, ENEMY)?);
        loop {
            find(env)?;
            if !skipped(env, env.global(G_OTHER))? {
                break;
            }
        }
        if env.global(G_OTHER) == 0 {
            loop {
                let me = env.global(G_SELF);
                if env.global(G_OTHER) == env.field(me, ENEMY)? {
                    break;
                }
                find(env)?;
                if !skipped(env, env.global(G_OTHER))? {
                    break;
                }
            }
        }
        let me = env.global(G_SELF);
        let enemy = env.field(me, ENEMY)?;
        if enemy != 0 {
            env.call(F_SPEC_UPDATE, &[ent(enemy)])?;
        }
        let other = env.global(G_OTHER);
        if other != 0 {
            let me = env.global(G_SELF);
            env.set_field(me, ENEMY, other)?;
            let adjust = env.global(G_ADJUST);
            let camera = if adjust != 0 { env.call_function(adjust as usize, &[ent(env.global(G_OTHER))])?[0] } else { other };
            let me = env.global(G_SELF);
            env.set_field(me, CAMERA, camera)?;
            let camera = env.field(me, CAMERA)?;
            if camera != 0 {
                env.set_field(me, DATAENT, camera)?;
            } else {
                let enemy = env.field(me, ENEMY)?;
                env.set_field(me, DATAENT, enemy)?;
                env.set_field(me, CAMERA, enemy)?;
            }
            let other = env.global(G_OTHER);
            env.call(F_SPEC_UPDATE, &[ent(other)])?;
        }
        let me = env.global(G_SELF);
        env.call(F_SCORE_SEND, &[ent(me)])?;
        let me = env.global(G_SELF);
        if env.field(me, ENEMY)? != 0 {
            let note = env.global(G_NOTE);
            env.set_field_float(note, SENDFLAGS, 1.0)?;
            return Ok(float(1.0));
        }
        Ok(float(0.0))
    }),
};

/// `spectator_to_player` (`server/spectator.qc`): observer `self` asks
/// to play. When it may join (and no mode takes over), it joins at once
/// without team choice to make (no open team, no team game, a campaign,
/// balanced teams, a banned team change or a team already set): playing
/// time kept with `rm_active`, put in the best team with balanced teams
/// or in campaigns, spawned, given voice chat, announced and sent the
/// weapon scores. Else its client is asked to pick a team. Switched by
/// `sv_rust_spectator`.
pub(super) const SPECTATOR_TO_PLAYER: Rule = Rule {
    function: "spectator_to_player",
    cvar: "sv_rust_spectator",
    code: 0xb7d129759dbbed6b,
    parms: &[],
    returns: 0,
    fields: &["parm_idlesince", "wasplayer", "team", "dmg_inflictor", "classname", "play_time", "netname"],
    globals: &[
        "self",
        "time",
        "team1",
        "team2",
        "team3",
        "team4",
        "team_teams",
        "g_campaign",
        "g_balance_teams",
        "g_changeteam_banned",
        "rm_active",
        "SP_PLAYTIME",
        "g_balance_teams_force",
        "campaign_bots_may_start",
        "msg_entity",
    ],
    calls: &[
        "client_join_allowed",
        "plugin_chain_spectator_to_player_handle",
        "team_teams_allowed",
        "score_player_set",
        "team_join_best",
        "PutClientInServer",
        "voip_setup",
        "print_all",
        "weapon_score_send",
        "vm_WriteByte",
    ],
    strings: &["player", "^4{1}^4 is playing now", ""],
    run: RuleRun::Acts(|env, _| {
        const IDLESINCE: usize = 0;
        const WASPLAYER: usize = 1;
        const TEAM: usize = 2;
        const INFLICTOR: usize = 3;
        const CLASSNAME: usize = 4;
        const PLAY_TIME: usize = 5;
        const NETNAME: usize = 6;
        const G_SELF: usize = 0;
        const G_TIME: usize = 1;
        const G_TEAM1: usize = 2;
        const G_TEAMS: usize = 6;
        const G_CAMPAIGN: usize = 7;
        const G_BALANCE: usize = 8;
        const G_BANNED: usize = 9;
        const G_RM: usize = 10;
        const G_PLAYTIME: usize = 11;
        const G_FORCE: usize = 12;
        const G_BOTS_START: usize = 13;
        const G_MSG_ENTITY: usize = 14;
        const F_JOIN_ALLOWED: usize = 0;
        const F_PLUGIN: usize = 1;
        const F_TEAMS_ALLOWED: usize = 2;
        const F_SCORE_SET: usize = 3;
        const F_JOIN_BEST: usize = 4;
        const F_PUT: usize = 5;
        const F_VOIP: usize = 6;
        const F_PRINT_ALL: usize = 7;
        const F_SCORE_SEND: usize = 8;
        const F_WRITE_BYTE: usize = 9;
        /// `PRINT_INFO`, `MSG_ONE`, `SVC_TEMPENTITY`,
        /// `NET_TE_CSQC_TEAMSELECT`.
        const PRINT_INFO: f32 = 1.0;
        const MSG_ONE: f32 = 1.0;
        const SVC_TEMPENTITY: f32 = 23.0;
        const NET_TE_CSQC_TEAMSELECT: f32 = 112.0;
        let done = |env: &RuleEnv| Ok(Some([env.vm.globals[0]; 3]));
        if !Vm::truth(env.call(F_JOIN_ALLOWED, &[])?[0]) {
            return done(env);
        }
        let me = env.global(G_SELF);
        env.set_field_float(me, IDLESINCE, env.global_float(G_TIME))?;
        if Vm::truth(env.call(F_PLUGIN, &[])?[0]) {
            return done(env);
        }
        let me = env.global(G_SELF);
        env.call(F_TEAMS_ALLOWED, &[ent(me)])?;
        let teams: f32 = (0..4).map(|i| env.global_float(G_TEAM1 + i)).fold(0.0, |a, b| a + b);
        let skip_team_select = teams == -3.0;
        let me = env.global(G_SELF);
        let join = skip_team_select
            || !env.global_true(G_TEAMS)
            || env.global_true(G_CAMPAIGN)
            || env.global_true(G_BALANCE)
            || (env.field_true(me, WASPLAYER)? && env.global_true(G_BANNED))
            || env.field_float(me, TEAM)? > 0.0;
        if !join {
            env.set_global(G_MSG_ENTITY, me);
            env.call(F_WRITE_BYTE, &[arg(MSG_ONE), arg(SVC_TEMPENTITY)])?;
            env.call(F_WRITE_BYTE, &[arg(MSG_ONE), arg(NET_TE_CSQC_TEAMSELECT)])?;
            return done(env);
        }
        env.set_field(me, INFLICTOR, 0)?;
        env.set_field(me, CLASSNAME, env.string(0)[0])?;
        if env.global_true(G_RM) {
            let played = env.global_float(G_TIME) - env.field_float(me, PLAY_TIME)?;
            let sp = env.global(G_PLAYTIME);
            env.call(F_SCORE_SET, &[ent(me), [sp, 0, 0], arg(played)])?;
        }
        if env.global_true(G_CAMPAIGN) || env.global_true(G_BALANCE) || env.global_true(G_FORCE) {
            let me = env.global(G_SELF);
            env.call(F_JOIN_BEST, &[ent(me), arg(1.0)])?;
        }
        if env.global_true(G_CAMPAIGN) {
            env.set_global_float(G_BOTS_START, 1.0);
        }
        env.call(F_PUT, &[])?;
        let me = env.global(G_SELF);
        env.call(F_VOIP, &[ent(me)])?;
        let me = env.global(G_SELF);
        if env.field_is(me, CLASSNAME, b"player")? {
            let netname = env.field(me, NETNAME)?;
            let (format, empty) = (env.string(1), env.string(2));
            env.call(F_PRINT_ALL, &[arg(PRINT_INFO), format, [netname, 0, 0], empty, empty])?;
        }
        let me = env.global(G_SELF);
        env.call(F_SCORE_SEND, &[ent(me)])?;
        done(env)
    }),
};

/// `client_team_change_kill` (`server/client.qc`): player `self` asks to
/// die (`destteam` 0) or to change team (`destteam`, -1 for any). Without
/// a countdown running it dies at once when `g_balance_kill_delay` is not
/// positive, when it does not play or is dead, or when the team change
/// may be fast; else a countdown sprite is attached above its head
/// (`g_balance_kill_delay` seconds rounded up, its first tick delayed by
/// `lip` twentieths of a second) and it is told when it dies. A running
/// countdown takes the new team and its colour. Switched by
/// `sv_rust_kill`.
pub(super) const CLIENT_TEAM_CHANGE_KILL: Rule = Rule {
    function: "client_team_change_kill",
    cvar: "sv_rust_kill",
    code: 0x43c052ac2a752e6a,
    parms: &[1],
    returns: 0,
    fields: &["killindicator", "team", "colormod", "classname", "deadflag", "owner", "scale", "think", "nextthink", "lip", "cnt", "count"],
    globals: &["self", "g_balance_kill_delay", "DEAD_NO", "time"],
    calls: &[
        "team_color",
        "client_kill_now",
        "spawn",
        "setattachment",
        "setorigin",
        "client_killindicator_think",
        "ceil",
        "vm_ftos",
        "vm_strcat",
        "vm_sprint",
        "team_fast_switch_allowed",
    ],
    strings: &["player", "", "^1You'll be dead in ", " seconds\n"],
    run: RuleRun::Acts(|env, args| {
        const INDICATOR: usize = 0;
        const TEAM: usize = 1;
        const COLORMOD: usize = 2;
        const CLASSNAME: usize = 3;
        const DEADFLAG: usize = 4;
        const OWNER: usize = 5;
        const SCALE: usize = 6;
        const THINK: usize = 7;
        const NEXTTHINK: usize = 8;
        const LIP: usize = 9;
        const CNT: usize = 10;
        const COUNT: usize = 11;
        const G_SELF: usize = 0;
        const G_DELAY: usize = 1;
        const G_DEAD_NO: usize = 2;
        const G_TIME: usize = 3;
        const F_TEAM_COLOR: usize = 0;
        const F_KILL_NOW: usize = 1;
        const F_SPAWN: usize = 2;
        const F_ATTACH: usize = 3;
        const F_SETORIGIN: usize = 4;
        const F_THINK: usize = 5;
        const F_CEIL: usize = 6;
        const F_FTOS: usize = 7;
        const F_STRCAT: usize = 8;
        const F_SPRINT: usize = 9;
        const F_FAST_SWITCH: usize = 10;
        let dest = args[0][0];
        let me = env.global(G_SELF);
        if env.field(me, INDICATOR)? == 0 {
            // The QuakeC's `||` stops at the first true test.
            let now = env.global_float(G_DELAY) <= 0.0
                || !env.field_is(me, CLASSNAME, b"player")?
                || env.field_float(me, DEADFLAG)? != env.global_float(G_DEAD_NO)
                || Vm::truth(env.call(F_FAST_SWITCH, &[ent(me), [dest, 0, 0]])?[0]);
            let me = env.global(G_SELF);
            if now {
                env.call(F_KILL_NOW, &[ent(me), [dest, 0, 0]])?;
            } else {
                let e = env.call(F_SPAWN, &[])?[0];
                env.set_field(me, INDICATOR, e)?;
                let e = env.field(me, INDICATOR)?;
                env.set_field(e, OWNER, me)?;
                let e = env.field(me, INDICATOR)?;
                env.set_field_float(e, SCALE, 0.5)?;
                let e = env.field(me, INDICATOR)?;
                env.set_field(e, TEAM, dest)?;
                let e = env.field(me, INDICATOR)?;
                let empty = env.string(1);
                env.call(F_ATTACH, &[ent(e), ent(me), empty])?;
                let me = env.global(G_SELF);
                let e = env.field(me, INDICATOR)?;
                env.call(F_SETORIGIN, &[ent(e), vec3([0.0, 0.0, 52.0])])?;
                let me = env.global(G_SELF);
                let e = env.field(me, INDICATOR)?;
                env.set_field(e, THINK, env.function(F_THINK))?;
                let e = env.field(me, INDICATOR)?;
                let at = env.global_float(G_TIME) + env.field_float(me, LIP)? * 0.05;
                env.set_field_float(e, NEXTTHINK, at)?;
                let delay = env.global(G_DELAY);
                let cnt = env.call(F_CEIL, &[[delay, 0, 0]])?[0];
                let me = env.global(G_SELF);
                let e = env.field(me, INDICATOR)?;
                env.set_field(e, CNT, cnt)?;
                let delay = env.global(G_DELAY);
                let up = f32::from_bits(env.call(F_CEIL, &[[delay, 0, 0]])?[0]);
                let me = env.global(G_SELF);
                let e = env.field(me, INDICATOR)?;
                env.set_field_float(e, COUNT, bound(0.0, up, 10.0))?;
                let cnt = env.field(e, CNT)?;
                let seconds = env.call(F_FTOS, &[[cnt, 0, 0]])?;
                let (head, tail) = (env.string(2), env.string(3));
                let text = env.call(F_STRCAT, &[head, seconds, tail])?;
                let me = env.global(G_SELF);
                env.call(F_SPRINT, &[ent(me), text])?;
                let me = env.global(G_SELF);
                env.set_field_float(me, LIP, 0.0)?;
            }
        }
        let me = env.global(G_SELF);
        let e = env.field(me, INDICATOR)?;
        if e != 0 {
            env.set_field(e, TEAM, dest)?;
            let color = if Vm::truth(dest) { env.call(F_TEAM_COLOR, &[[dest, 0, 0]])? } else { [0; 3] };
            let me = env.global(G_SELF);
            let e = env.field(me, INDICATOR)?;
            env.set_field_vec(e, COLORMOD, [f32::from_bits(color[0]), f32::from_bits(color[1]), f32::from_bits(color[2])])?;
        }
        Ok(Some([env.vm.globals[0]; 3]))
    }),
};

/// `client_killindicator_think` (`server/client.qc`): a kill countdown's
/// tick each second. Removed (and its owner's link cleared) when the
/// owner no longer plays; at 0 the owner dies (to its new team, if any);
/// else from 10 down the number's sprite and voice, and the owner and
/// its spectators told of the coming team change or suicide. Switched by
/// `sv_rust_kill`.
pub(super) const CLIENT_KILLINDICATOR_THINK: Rule = Rule {
    function: "client_killindicator_think",
    cvar: "sv_rust_kill",
    code: 0xa652429007675a9a,
    parms: &[],
    returns: 0,
    fields: &["owner", "classname", "killindicator", "cnt", "team", "nextthink"],
    globals: &["self", "time"],
    calls: &["remove", "client_kill_now", "vm_ftos", "vm_strcat", "setmodel", "announce", "print_to_spec", "team_colored_name"],
    strings: &[
        "player",
        "models/sprites/",
        ".spr32",
        "announcer/robotic/",
        ".wav",
        "",
        "Changing team in {1} seconds",
        "Changing to {1} in {2} seconds",
        "^1Suicide in {1} seconds",
    ],
    run: RuleRun::Acts(|env, _| {
        const OWNER: usize = 0;
        const CLASSNAME: usize = 1;
        const INDICATOR: usize = 2;
        const CNT: usize = 3;
        const TEAM: usize = 4;
        const NEXTTHINK: usize = 5;
        const F_REMOVE: usize = 0;
        const F_KILL_NOW: usize = 1;
        const F_FTOS: usize = 2;
        const F_STRCAT: usize = 3;
        const F_SETMODEL: usize = 4;
        const F_ANNOUNCE: usize = 5;
        const F_PRINT_TO_SPEC: usize = 6;
        const F_TEAM_NAME: usize = 7;
        /// `PRINT_CENTER`.
        const PRINT_CENTER: f32 = 0.0;
        let done = |env: &RuleEnv| Ok(Some([env.vm.globals[0]; 3]));
        let me = env.global(0);
        let owner = env.field(me, OWNER)?;
        if !env.field_is(owner, CLASSNAME, b"player")? {
            env.set_field(owner, INDICATOR, 0)?;
            env.call(F_REMOVE, &[ent(me)])?;
            return done(env);
        }
        if env.field_float(me, CNT)? <= 0.0 {
            let team = env.field(me, TEAM)?;
            env.call(F_KILL_NOW, &[ent(owner), [team, 0, 0]])?;
            return done(env);
        }
        let ftos_cnt = |env: &mut RuleEnv| -> anyhow::Result<[u32; 3]> {
            let me = env.global(0);
            let cnt = env.field(me, CNT)?;
            env.call(F_FTOS, &[[cnt, 0, 0]])
        };
        if env.field_float(me, CNT)? <= 10.0 {
            let n = ftos_cnt(env)?;
            let (head, tail) = (env.string(1), env.string(2));
            let model = env.call(F_STRCAT, &[head, n, tail])?;
            let me = env.global(0);
            env.call(F_SETMODEL, &[ent(me), model])?;
        }
        let me = env.global(0);
        if env.field_float(me, CNT)? <= 10.0 {
            let owner = env.field(me, OWNER)?;
            let n = ftos_cnt(env)?;
            let (head, tail) = (env.string(3), env.string(4));
            let sound = env.call(F_STRCAT, &[head, n, tail])?;
            let empty = env.string(5);
            env.call(F_ANNOUNCE, &[ent(owner), sound, empty])?;
        }
        let me = env.global(0);
        let owner = env.field(me, OWNER)?;
        let team = env.field_float(env.field(owner, INDICATOR)?, TEAM)?;
        let empty = env.string(5);
        if team != 0.0 {
            if team == -1.0 {
                let n = ftos_cnt(env)?;
                let text = env.string(6);
                env.call(F_PRINT_TO_SPEC, &[ent(owner), arg(PRINT_CENTER), text, n, empty, empty])?;
            } else {
                let name = env.call(F_TEAM_NAME, &[arg(team)])?;
                let n = ftos_cnt(env)?;
                let text = env.string(7);
                env.call(F_PRINT_TO_SPEC, &[ent(owner), arg(PRINT_CENTER), text, name, n, empty])?;
            }
        } else {
            let n = ftos_cnt(env)?;
            let text = env.string(8);
            env.call(F_PRINT_TO_SPEC, &[ent(owner), arg(PRINT_CENTER), text, n, empty, empty])?;
        }
        let me = env.global(0);
        env.set_field_float(me, NEXTTHINK, env.global_float(1) + 1.0)?;
        env.set_field_float(me, CNT, env.field_float(me, CNT)? - 1.0)?;
        done(env)
    }),
};

/// `timeout_handler_think` (`server/timeout.qc`): the timeout entity's
/// tick. Before the pause, the lead time counts down a second at a time
/// in the game status; then the game pauses (flood counters cleared,
/// real players' views frozen, slow motion). During the pause the time
/// left counts down (a warning at `sv_timeout_resumetime`) in slow-motion
/// ticks; at its end, or when resumed by command, the views are freed
/// (at its end), the status cleared and the entity removed. Switched by
/// `sv_rust_timeout`.
pub(super) const TIMEOUT_HANDLER_THINK: Rule = Rule {
    function: "timeout_handler_think",
    cvar: "sv_rust_timeout",
    code: 0xd473bd28587cfafd,
    parms: &[],
    returns: 0,
    fields: &[
        "nextthink",
        "flags",
        "floodcontrol_chat",
        "floodcontrol_chatteam",
        "floodcontrol_chattell",
        "floodcontrol_voice",
        "floodcontrol_voiceteam",
        "classname",
        "lastV_angle",
        "v_angle",
        "fixangle",
    ],
    globals: &["self", "time", "timeout_status", "timeout_remaining_leadtime", "timeout_remaining_time", "client_max_count"],
    calls: &["timeout_text", "game_status_set", "nextent", "vm_num_for_edict", "clienttype", "slowmo_update", "cvar", "sound_play2all", "remove"],
    strings: &["", "player", "sv_timeout_resumetime", "announcer/robotic/prepareforbattle.wav"],
    run: RuleRun::Acts(|env, _| {
        const NEXTTHINK: usize = 0;
        const FLAGS: usize = 1;
        const FLOOD_FIRST: usize = 2;
        const CLASSNAME: usize = 7;
        const LAST_V_ANGLE: usize = 8;
        const V_ANGLE: usize = 9;
        const FIXANGLE: usize = 10;
        const G_SELF: usize = 0;
        const G_TIME: usize = 1;
        const G_STATUS: usize = 2;
        const G_LEADTIME: usize = 3;
        const G_REMAINING: usize = 4;
        const G_MAX: usize = 5;
        const F_TEXT: usize = 0;
        const F_STATUS_SET: usize = 1;
        const F_NEXT: usize = 2;
        const F_NUM: usize = 3;
        const F_CLIENTTYPE: usize = 4;
        const F_SLOWMO: usize = 5;
        const F_CVAR: usize = 6;
        const F_SOUND: usize = 7;
        const F_REMOVE: usize = 8;
        /// `TIMEOUT_SLOWMO_VALUE`, `CLIENTTYPE_REAL`.
        const TIMEOUT_SLOWMO_VALUE: f32 = 0.0001;
        const CLIENTTYPE_REAL: f32 = 1.0;
        const FL_CLIENT: i32 = 8;
        let done = |env: &RuleEnv| Ok(Some([env.vm.globals[0]; 3]));
        // The game status line: `text`, or the timeout's when `None`.
        let status = |env: &mut RuleEnv, text: Option<[u32; 3]>| -> anyhow::Result<()> {
            let text = match text {
                Some(t) => t,
                None => env.call(F_TEXT, &[arg(0.0)])?,
            };
            let empty = env.string(0);
            env.call(F_STATUS_SET, &[text, arg(2.0), empty, empty, empty])?;
            Ok(())
        };
        // Each client, or with `real` each real player, given to `act`.
        let for_each = |env: &mut RuleEnv, real: bool, act: &dyn Fn(&mut RuleEnv, u32) -> anyhow::Result<()>| -> anyhow::Result<()> {
            let mut e = 0;
            loop {
                e = env.call(F_NEXT, &[ent(e)])?[0];
                if e == 0 || !(f32::from_bits(env.call(F_NUM, &[ent(e)])?[0]) <= env.global_float(G_MAX)) {
                    return Ok(());
                }
                if bitand(env.field_float(e, FLAGS)?, FL_CLIENT) == 0.0 {
                    continue;
                }
                if real && (f32::from_bits(env.call(F_CLIENTTYPE, &[ent(e)])?[0]) != CLIENTTYPE_REAL || !env.field_is(e, CLASSNAME, b"player")?) {
                    continue;
                }
                act(env, e)?;
            }
        };
        let st = env.global_float(G_STATUS);
        if st == 1.0 {
            if env.global_float(G_LEADTIME) > 0.0 {
                status(env, None)?;
                env.set_global_float(G_LEADTIME, env.global_float(G_LEADTIME) - 1.0);
                let me = env.global(G_SELF);
                env.set_field_float(me, NEXTTHINK, env.global_float(G_TIME) + 1.0)?;
                return done(env);
            }
            env.set_global_float(G_STATUS, 2.0);
            for_each(env, false, &|env, e| {
                for k in (FLOOD_FIRST..FLOOD_FIRST + 5).rev() {
                    env.set_field_float(e, k, 0.0)?;
                }
                Ok(())
            })?;
            for_each(env, true, &|env, e| {
                let angle = env.field_vec(e, V_ANGLE)?;
                env.set_field_vec(e, LAST_V_ANGLE, angle)
            })?;
            let me = env.global(G_SELF);
            env.set_field_float(me, NEXTTHINK, env.global_float(G_TIME))?;
            env.call(F_SLOWMO, &[])?;
        } else if st == 2.0 {
            if env.global_float(G_REMAINING) > 0.0 {
                status(env, None)?;
                let name = env.string(2);
                let resume = f32::from_bits(env.call(F_CVAR, &[name])?[0]);
                if env.global_float(G_REMAINING) == resume {
                    let sound = env.string(3);
                    env.call(F_SOUND, &[sound])?;
                }
                env.set_global_float(G_REMAINING, env.global_float(G_REMAINING) - 1.0);
                let me = env.global(G_SELF);
                env.set_field_float(me, NEXTTHINK, env.global_float(G_TIME) + TIMEOUT_SLOWMO_VALUE)?;
                return done(env);
            }
            env.set_global_float(G_STATUS, 0.0);
            env.set_global_float(G_REMAINING, 0.0);
            for_each(env, true, &|env, e| env.set_field_float(e, FIXANGLE, 0.0))?;
            let empty = env.string(0);
            status(env, Some(empty))?;
            let me = env.global(G_SELF);
            env.call(F_REMOVE, &[ent(me)])?;
        } else if st == 0.0 {
            let empty = env.string(0);
            status(env, Some(empty))?;
            let me = env.global(G_SELF);
            env.call(F_REMOVE, &[ent(me)])?;
        }
        done(env)
    }),
};

/// `weapon_throw` (`server/weapon.qc`): player `self` drops its weapon
/// at `velo`, `doreduce` for a drop that takes ammunition with it. Not
/// with no weapon, when a mode forbids it, with `g_pickup_nodrop`, nor a
/// reducing drop with `g_weapon_stay` 1; an akimbo ghost's copy goes
/// first, else only throwable weapons with weapon pickups on. The
/// weapon leaves the player (who switches to its best) and is thrown
/// from its centre; a living real player is told what it dropped.
/// Switched by `sv_rust_weapon_throw`.
pub(super) const WEAPON_THROW: Rule = Rule {
    function: "weapon_throw",
    cvar: "sv_rust_weapon_throw",
    code: 0x49401ee9fd885656,
    parms: &[3, 1],
    returns: 0,
    fields: &["weapon", "weapons", "weapons_extra", "origin", "mins", "maxs", "health", "message"],
    globals: &["self", "g_pickup_nodrop", "g_weapon_stay", "g_pickup_items", "g_pickup_weapons"],
    calls: &[
        "plugin_chain_weapon_throw_allowed",
        "weapon_info",
        "akimbo_weapon_throw",
        "weapon_throwable",
        "weapon_best",
        "weapon_switch_force",
        "weapon_throw_new",
        "clienttype",
        "vm_ftos",
        "item_counter_field_name",
        "print_to",
    ],
    strings: &["You dropped the ^2{1}", "You dropped the ^2{1} with {2} {3}", ""],
    run: RuleRun::Acts(|env, args| {
        use rexuiz_game::quakec::add;
        const WEAPON: usize = 0;
        const WEAPONS: usize = 1;
        const WEAPONS_EXTRA: usize = 2;
        const ORIGIN: usize = 3;
        const MINS: usize = 4;
        const MAXS: usize = 5;
        const HEALTH: usize = 6;
        const MESSAGE: usize = 7;
        const G_SELF: usize = 0;
        const G_NODROP: usize = 1;
        const G_STAY: usize = 2;
        const G_ITEMS: usize = 3;
        const G_WEAPONS: usize = 4;
        const F_ALLOWED: usize = 0;
        const F_INFO: usize = 1;
        const F_AKIMBO: usize = 2;
        const F_THROWABLE: usize = 3;
        const F_BEST: usize = 4;
        const F_SWITCH_FORCE: usize = 5;
        const F_THROW_NEW: usize = 6;
        const F_CLIENTTYPE: usize = 7;
        const F_FTOS: usize = 8;
        const F_COUNTER_NAME: usize = 9;
        const F_PRINT_TO: usize = 10;
        /// `PRINT_INFO`, `CLIENTTYPE_REAL`.
        const PRINT_INFO: f32 = 1.0;
        const CLIENTTYPE_REAL: f32 = 1.0;
        let done = |env: &RuleEnv| Ok(Some([env.vm.globals[0]; 3]));
        let (velo, doreduce) = (args[0], args[1][0]);
        let me = env.global(G_SELF);
        let w = env.field(me, WEAPON)?;
        if f32::from_bits(w) == 0.0 {
            return done(env);
        }
        if !Vm::truth(env.call(F_ALLOWED, &[[doreduce, 0, 0]])?[0]) {
            return done(env);
        }
        if env.global_true(G_NODROP) {
            return done(env);
        }
        if Vm::truth(doreduce) && env.global_float(G_STAY) == 1.0 {
            return done(env);
        }
        let wi = env.call(F_INFO, &[[w, 0, 0]])?[0];
        let akimbo = Vm::truth(env.call(F_AKIMBO, &[[w, 0, 0]])?[0]);
        if !akimbo
            && (!env.global_true(G_ITEMS) || !env.global_true(G_WEAPONS) || !Vm::truth(env.call(F_THROWABLE, &[[w, 0, 0]])?[0]))
        {
            return done(env);
        }
        let me = env.global(G_SELF);
        let held = bitand(env.field_float(me, WEAPONS)?, env.field_float(wi, WEAPONS)? as i32) != 0.0
            || bitand(env.field_float(me, WEAPONS_EXTRA)?, env.field_float(wi, WEAPONS_EXTRA)? as i32) != 0.0;
        if !held {
            return done(env);
        }
        if !akimbo {
            for k in [WEAPONS, WEAPONS_EXTRA] {
                let mask = -1.0 - env.field_float(wi, k)?;
                let have = env.field_float(me, k)?;
                env.set_field_float(me, k, bitand(have, mask as i32))?;
            }
            let best = env.call(F_BEST, &[ent(me)])?;
            let me = env.global(G_SELF);
            env.call(F_SWITCH_FORCE, &[ent(me), best])?;
        }
        let me = env.global(G_SELF);
        let (origin, mins, maxs) = (env.field_vec(me, ORIGIN)?, env.field_vec(me, MINS)?, env.field_vec(me, MAXS)?);
        let center = add(origin, scale(add(mins, maxs), 0.5));
        let a = env.call(F_THROW_NEW, &[ent(me), [w, 0, 0], [doreduce, 0, 0], vec3(center), velo])?;
        let ax = f32::from_bits(a[0]);
        if ax < 0.0 {
            return done(env);
        }
        let me = env.global(G_SELF);
        if env.field_float(me, HEALTH)? >= 1.0 && f32::from_bits(env.call(F_CLIENTTYPE, &[ent(me)])?[0]) == CLIENTTYPE_REAL {
            let message = env.field(wi, MESSAGE)?;
            let empty = env.string(2);
            if ax == 0.0 {
                let text = env.string(0);
                let me = env.global(G_SELF);
                env.call(F_PRINT_TO, &[ent(me), arg(PRINT_INFO), text, [message, 0, 0], empty, empty])?;
            } else {
                let amount = env.call(F_FTOS, &[[a[1], 0, 0]])?;
                let name = env.call(F_COUNTER_NAME, &[[a[0], 0, 0]])?;
                let text = env.string(1);
                let me = env.global(G_SELF);
                env.call(F_PRINT_TO, &[ent(me), arg(PRINT_INFO), text, [message, 0, 0], amount, name])?;
            }
        }
        done(env)
    }),
};

/// `weapon_throw_new` (`server/weapon.qc`): weapon `wpn` of `own` spawned
/// as a dropped item at `org` moving at `velo`, in `own`'s colours, out
/// of solids and a pickup half a second later. With `doreduce` or
/// `g_weapon_throw_mode`, it takes `own`'s ammunition of its kind (as
/// much as the item would hold, all of it when that is none). Returns
/// (ammo item code, ammunition taken, 0), '0 0 0' for the superweapon or
/// an ammo-less weapon (unless `g_weapon_throw_noammo`), and '-1 0 0'
/// when the item could not start. Switched by `sv_rust_weapon_throw`.
pub(super) const WEAPON_THROW_NEW: Rule = Rule {
    function: "weapon_throw_new",
    cvar: "sv_rust_weapon_throw",
    code: 0xb3f9e6ea4b788bf8,
    parms: &[1, 1, 1, 3, 3],
    returns: 3,
    fields: &["classname", "velocity", "owner", "enemy", "colormap", "think", "nextthink"],
    globals: &["self", "item_start_failed", "time", "g_weapon_throw_noammo", "g_weapon_throw_mode"],
    calls: &[
        "spawn",
        "setorigin",
        "weapon_ammo_item_code",
        "weapon_defaultspawnfunc",
        "entity_move_out_of_solid_with_type",
        "weapon_thrown_think",
        "item_counter_field",
        "min",
    ],
    strings: &["droppedweapon"],
    run: RuleRun::Acts(|env, args| {
        const CLASSNAME: usize = 0;
        const VELOCITY: usize = 1;
        const OWNER: usize = 2;
        const ENEMY: usize = 3;
        const COLORMAP: usize = 4;
        const THINK: usize = 5;
        const NEXTTHINK: usize = 6;
        const G_SELF: usize = 0;
        const G_FAILED: usize = 1;
        const G_TIME: usize = 2;
        const G_NOAMMO: usize = 3;
        const G_MODE: usize = 4;
        const F_SPAWN: usize = 0;
        const F_SETORIGIN: usize = 1;
        const F_AMMO_CODE: usize = 2;
        const F_SPAWNFUNC: usize = 3;
        const F_OUT_OF_SOLID: usize = 4;
        const F_THROWN_THINK: usize = 5;
        const F_COUNTER_FIELD: usize = 6;
        const F_MIN: usize = 7;
        /// `ITEM_SUPERWEAPON`, `TRACE_MOVE_NORMAL`.
        const ITEM_SUPERWEAPON: f32 = 4096.0;
        const TRACE_MOVE_NORMAL: f32 = 0.0;
        let (own, wpn, doreduce, org, velo) = (args[0][0], args[1][0], args[2][0], args[3], args[4]);
        let wep = env.call(F_SPAWN, &[])?[0];
        env.call(F_SETORIGIN, &[ent(wep), org])?;
        env.set_field(wep, CLASSNAME, env.string(0)[0])?;
        env.set_field_vec(wep, VELOCITY, [f32::from_bits(velo[0]), f32::from_bits(velo[1]), f32::from_bits(velo[2])])?;
        env.set_field(wep, ENEMY, own)?;
        env.set_field(wep, OWNER, own)?;
        env.set_field(wep, COLORMAP, env.field(own, COLORMAP)?)?;
        let wa = f32::from_bits(env.call(F_AMMO_CODE, &[[wpn, 0, 0]])?[0]);
        let oldself = env.global(G_SELF);
        env.set_global(G_SELF, wep);
        env.call(F_SPAWNFUNC, &[[wpn, 0, 0]])?;
        env.set_global(G_SELF, oldself);
        if env.global_true(G_FAILED) {
            return Ok(Some(vec3([-1.0, 0.0, 0.0])));
        }
        env.call(F_OUT_OF_SOLID, &[ent(wep), arg(TRACE_MOVE_NORMAL)])?;
        env.set_field(wep, THINK, env.function(F_THROWN_THINK))?;
        env.set_field_float(wep, NEXTTHINK, env.global_float(G_TIME) + 0.5)?;
        if wa == ITEM_SUPERWEAPON || (wa == 0.0 && !env.global_true(G_NOAMMO)) {
            return Ok(Some(vec3([0.0; 3])));
        }
        let mut thisammo = 0.0;
        if Vm::truth(doreduce) || env.global_true(G_MODE) {
            let ofs = env.call(F_COUNTER_FIELD, &[arg(wa)])?[0];
            if ofs != 0 {
                let read = |env: &RuleEnv, e: u32| -> anyhow::Result<f32> {
                    Ok(f32::from_bits(env.field_by_ofs(e, ofs)?.ok_or_else(|| anyhow::anyhow!("ammunition past the fields"))?))
                };
                thisammo = f32::from_bits(env.call(F_MIN, &[arg(read(env, own)?), arg(read(env, wep)?)])?[0]);
                if thisammo <= 0.0 {
                    thisammo = read(env, own)?;
                }
                env.set_field_by_ofs(wep, ofs, thisammo.to_bits())?;
                let left = read(env, own)? - thisammo;
                env.set_field_by_ofs(own, ofs, left.to_bits())?;
            }
        }
        Ok(Some(vec3([wa * 1.0 + thisammo * 0.0, wa * 0.0 + thisammo * 1.0, wa * 0.0 + thisammo * 0.0])))
    }),
};

/// `item_drop_required` (`server/item.qc`): with a weapon limit
/// (`g_pickup_weapons_max`, weapon and item pickups on, drops allowed),
/// whether player `pl`, holding as many weapons as the limit, stands on
/// a weapon item it lacks, so that it must drop one to take it.
/// Switched by `sv_rust_weapon_throw`.
pub(super) const ITEM_DROP_REQUIRED: Rule = Rule {
    function: "item_drop_required",
    cvar: "sv_rust_weapon_throw",
    code: 0xc5a698d31e10e79d,
    parms: &[1],
    returns: 1,
    fields: &["weapon", "weapons", "weapons_extra", "enemy", "origin", "mins", "maxs", "solid", "absmin", "absmax", "flags", "chain"],
    globals: &["g_pickup_weapons_max", "g_pickup_weapons", "g_pickup_items", "g_pickup_nodrop", "weapon_info_chain"],
    calls: &["vlen", "findradius", "math_boxes_overlap"],
    strings: &[],
    run: RuleRun::Acts(|env, args| {
        use rexuiz_game::quakec::add;
        const WEAPON: usize = 0;
        const WEAPONS: usize = 1;
        const WEAPONS_EXTRA: usize = 2;
        const ENEMY: usize = 3;
        const ORIGIN: usize = 4;
        const MINS: usize = 5;
        const MAXS: usize = 6;
        const SOLID: usize = 7;
        const ABSMIN: usize = 8;
        const ABSMAX: usize = 9;
        const FLAGS: usize = 10;
        const CHAIN: usize = 11;
        /// `SOLID_TRIGGER`, `FLAG_WEAPON`.
        const SOLID_TRIGGER: f32 = 1.0;
        const FLAG_WEAPON: i32 = 8192;
        let pl = args[0][0];
        if !env.global_true(0) || !env.global_true(1) || !env.global_true(2) || env.global_true(3) {
            return Ok(float(0.0));
        }
        // Whether one of the bits of `e`'s field `k` is set in `of`'s.
        let shares = |env: &RuleEnv, e: u32, of: u32, k: usize| -> anyhow::Result<bool> {
            Ok(bitand(env.field_float(e, k)?, env.field_float(of, k)? as i32) != 0.0)
        };
        let mut count = 0.0;
        let mut e = env.global(4);
        while e != 0 {
            if env.field_true(e, WEAPON)? && (shares(env, pl, e, WEAPONS)? || shares(env, pl, e, WEAPONS_EXTRA)?) {
                count += 1.0;
            }
            e = env.field(e, ENEMY)?;
        }
        if count < env.global_float(0) {
            return Ok(float(0.0));
        }
        let (origin, mins, maxs) = (env.field_vec(pl, ORIGIN)?, env.field_vec(pl, MINS)?, env.field_vec(pl, MAXS)?);
        let center = add(origin, scale(add(mins, maxs), 0.5));
        let size = f32::from_bits(env.call(0, &[vec3(sub(maxs, mins))])?[0]);
        let mut e = env.call(1, &[vec3(center), arg(size * 0.5)])?[0];
        while e != 0 {
            if e != pl && env.field_float(e, SOLID)? == SOLID_TRIGGER {
                let (amin, amax) = (env.field_vector(e, ABSMIN)?, env.field_vector(e, ABSMAX)?);
                let (bmin, bmax) = (env.field_vector(pl, ABSMIN)?, env.field_vector(pl, ABSMAX)?);
                if Vm::truth(env.call(2, &[amin, amax, bmin, bmax])?[0])
                    && bitand(env.field_float(e, FLAGS)?, FLAG_WEAPON) != 0.0
                    && ((env.field_true(e, WEAPONS)? && !shares(env, e, pl, WEAPONS)?)
                        || (env.field_true(e, WEAPONS_EXTRA)? && !shares(env, e, pl, WEAPONS_EXTRA)?))
                {
                    return Ok(float(1.0));
                }
            }
            e = env.field(e, CHAIN)?;
        }
        Ok(float(0.0))
    }),
};

/// `item_respawn_countdown` (`server/item.qc`): a powerup's last ten
/// seconds before it respawns, one tick a second. At the tenth the
/// waypoint goes and the item respawns; at the first the modes may name
/// the item, else the powerups (strength, shield, speed, invisibility,
/// jetpack, akimbo) get a coloured waypoint on the radar that fills as
/// it comes back; each tick plays the countdown sound and pings the
/// waypoint. Switched by `sv_rust_item_respawn`.
pub(super) const ITEM_RESPAWN_COUNTDOWN: Rule = Rule {
    function: "item_respawn_countdown",
    cvar: "sv_rust_item_respawn",
    code: 0x42e0c1f60fddefd8,
    parms: &[],
    returns: 0,
    fields: &["count", "waypointsprite_attached", "nextthink", "items"],
    globals: &["self", "time", "plugin_ItemName", "plugin_ItemColor", "world"],
    calls: &[
        "marker_Kill",
        "item_respawn",
        "plugin_chain_ItemRespawnCountDown",
        "marker_Spawn",
        "marker_UpdateTeamRadar",
        "marker_UpdateBuildFinished",
        "vm_sound",
        "marker_Ping",
    ],
    strings: &[
        "item-strength",
        "item-shield",
        "item-speed2",
        "item-invis2",
        "item-jetpack",
        "item-akimbo",
        "misc/itemrespawncountdown.wav",
    ],
    run: RuleRun::Acts(|env, _| {
        const COUNT: usize = 0;
        const WAYPOINT: usize = 1;
        const NEXTTHINK: usize = 2;
        const ITEMS: usize = 3;
        const G_SELF: usize = 0;
        const G_TIME: usize = 1;
        const G_NAME: usize = 2;
        const G_COLOR: usize = 3;
        const G_WORLD: usize = 4;
        const F_KILL: usize = 0;
        const F_RESPAWN: usize = 1;
        const F_PLUGIN: usize = 2;
        const F_SPAWN: usize = 3;
        const F_RADAR: usize = 4;
        const F_BUILD: usize = 5;
        const F_SOUND: usize = 6;
        const F_PING: usize = 7;
        /// `ITEM_RESPAWN_TICKS`, `RADARICON_POWERUP`, `CHAN_TRIGGER`,
        /// `VOL_BASE`, `ATTN_NORM`.
        const TICKS: f32 = 10.0;
        const RADARICON_POWERUP: f32 = 1.0;
        const CHAN_TRIGGER: f32 = 3.0;
        const VOL_BASE: f32 = 0.7;
        const ATTN_NORM: f32 = 0.5;
        /// The powerups' item bits, waypoint names (strings) and colours.
        const POWERUPS: [(f32, usize, [f32; 3]); 6] = [
            (4194304.0, 0, [0.0, 0.0, 1.0]),
            (16384.0, 1, [1.0, 0.0, 1.0]),
            (1048576.0, 2, [1.0, 1.0, 0.0]),
            (524288.0, 3, [0.0, 1.0, 0.0]),
            (16.0, 4, [0.5, 0.5, 0.5]),
            (64.0, 5, [0.0, 1.0, 1.0]),
        ];
        let me = env.global(G_SELF);
        if env.field_float(me, COUNT)? >= TICKS {
            let wp = env.field(me, WAYPOINT)?;
            if wp != 0 {
                env.call(F_KILL, &[ent(wp)])?;
            }
            env.call(F_RESPAWN, &[])?;
            return Ok(Some([env.vm.globals[0]; 3]));
        }
        env.set_field_float(me, NEXTTHINK, env.global_float(G_TIME) + 1.0)?;
        env.set_field_float(me, COUNT, env.field_float(me, COUNT)? + 1.0)?;
        if env.field_float(me, COUNT)? == 1.0 {
            env.set_global(G_NAME, 0);
            env.call(F_PLUGIN, &[])?;
            let me = env.global(G_SELF);
            let items = env.field_float(me, ITEMS)?;
            if let Some(&(_, name, color)) = POWERUPS.iter().find(|p| p.0 == items) {
                let name = env.string(name)[0];
                env.set_global(G_NAME, name);
                env.set_global_vec(G_COLOR, color);
            }
            if env.global(G_NAME) != 0 {
                let me = env.global(G_SELF);
                let name = [env.global(G_NAME), 0, 0];
                let world = [env.global(G_WORLD), 0, 0];
                let attached = [env.field_ofs(WAYPOINT), 0, 0];
                env.call(F_SPAWN, &[name, arg(0.0), arg(0.0), ent(me), vec3([0.0, 0.0, 64.0]), world, arg(0.0), ent(me), attached, arg(1.0)])?;
                let me = env.global(G_SELF);
                let wp = env.field(me, WAYPOINT)?;
                if wp != 0 {
                    let color = env.global_vec(G_COLOR);
                    env.call(F_RADAR, &[ent(wp), arg(RADARICON_POWERUP), vec3(color)])?;
                    let me = env.global(G_SELF);
                    let wp = env.field(me, WAYPOINT)?;
                    env.call(F_BUILD, &[ent(wp), arg(env.global_float(G_TIME) + TICKS)])?;
                }
            }
        }
        let me = env.global(G_SELF);
        let sound = env.string(6);
        env.call(F_SOUND, &[ent(me), arg(CHAN_TRIGGER), sound, arg(VOL_BASE), arg(ATTN_NORM)])?;
        let me = env.global(G_SELF);
        let wp = env.field(me, WAYPOINT)?;
        if wp != 0 {
            env.call(F_PING, &[ent(wp)])?;
        }
        Ok(Some([env.vm.globals[0]; 3]))
    }),
};

/// `player_info_spec_message` (`server/player/info.qc`): the spectator
/// list shown by player info entity `self` to client `other`: titled
/// for a spectator or for the player watched (with how to hide it), up
/// to seven real clients watching the owner by name (line breaks
/// dropped; anonymous spectators left out), then how many more. Kept in
/// `message` when anyone watches, else cleared. Switched by
/// `sv_rust_player_info`.
pub(super) const PLAYER_INFO_SPEC_MESSAGE: Rule = Rule {
    function: "player_info_spec_message",
    cvar: "sv_rust_player_info",
    code: 0x9b709b7a9cd809f7,
    parms: &[],
    returns: 0,
    fields: &["clientcamera", "owner", "flags", "client_flags", "netname", "message"],
    globals: &["self", "other", "client_max_count"],
    calls: &["nextent", "vm_num_for_edict", "clienttype", "vm_strreplace", "vm_strcat", "vm_ftos", "str_unzone_ifneeded", "str_zone_ifneeded"],
    strings: &[
        "^2Spectating this player:",
        "^2Spectating you:",
        "\n^9type ^7showspec 0^9 to hide\n",
        "\n",
        "",
        "\n^9(",
        " more)",
    ],
    run: RuleRun::Acts(|env, _| {
        const CAMERA: usize = 0;
        const OWNER: usize = 1;
        const FLAGS: usize = 2;
        const CLIENT_FLAGS: usize = 3;
        const NETNAME: usize = 4;
        const MESSAGE: usize = 5;
        const G_SELF: usize = 0;
        const G_OTHER: usize = 1;
        const G_MAX: usize = 2;
        const F_NEXT: usize = 0;
        const F_NUM: usize = 1;
        const F_CLIENTTYPE: usize = 2;
        const F_REPLACE: usize = 3;
        const F_STRCAT: usize = 4;
        const F_FTOS: usize = 5;
        const F_UNZONE: usize = 6;
        const F_ZONE: usize = 7;
        /// `CLIENT_FLAG_RM_ANONSPEC`, `CLIENTTYPE_REAL`.
        const CLIENT_FLAG_RM_ANONSPEC: i32 = 256;
        const CLIENTTYPE_REAL: f32 = 1.0;
        const FL_CLIENT: i32 = 8;
        // `SPECTATOR_IS_SPECTATING(e, owner)`.
        let watches = |env: &RuleEnv, e: u32| -> anyhow::Result<bool> {
            let owner = env.field(env.global(G_SELF), OWNER)?;
            Ok(env.field(e, CAMERA)? == owner && e != owner)
        };
        let isspec = watches(env, env.global(G_OTHER))?;
        let mut s = env.string(if isspec { 0 } else { 1 });
        if !isspec {
            let tail = env.string(2);
            s = env.call(F_STRCAT, &[s, tail])?;
        }
        let (mut spectators, mut hidden) = (0.0f32, 0.0f32);
        let mut e = 0;
        loop {
            e = env.call(F_NEXT, &[ent(e)])?[0];
            if e == 0 || !(f32::from_bits(env.call(F_NUM, &[ent(e)])?[0]) <= env.global_float(G_MAX)) {
                break;
            }
            if bitand(env.field_float(e, FLAGS)?, FL_CLIENT) == 0.0 || f32::from_bits(env.call(F_CLIENTTYPE, &[ent(e)])?[0]) != CLIENTTYPE_REAL {
                continue;
            }
            if !(watches(env, e)? && bitand(env.field_float(e, CLIENT_FLAGS)?, CLIENT_FLAG_RM_ANONSPEC) == 0.0) {
                continue;
            }
            spectators += 1.0;
            if spectators < 8.0 {
                let (newline, empty) = (env.string(3), env.string(4));
                let name = env.call(F_REPLACE, &[newline, empty, [env.field(e, NETNAME)?, 0, 0]])?;
                s = env.call(F_STRCAT, &[s, newline, name])?;
            } else {
                hidden += 1.0;
            }
        }
        if hidden != 0.0 {
            let n = env.call(F_FTOS, &[arg(hidden)])?;
            let (head, tail) = (env.string(5), env.string(6));
            s = env.call(F_STRCAT, &[s, head, n, tail])?;
        }
        let newline = env.string(3);
        s = env.call(F_STRCAT, &[s, newline])?;
        let me = env.global(G_SELF);
        let old = env.field(me, MESSAGE)?;
        env.call(F_UNZONE, &[[old, 0, 0]])?;
        let me = env.global(G_SELF);
        if spectators != 0.0 {
            let kept = env.call(F_ZONE, &[s])?[0];
            env.set_field(me, MESSAGE, kept)?;
        } else {
            env.set_field(me, MESSAGE, env.string(4)[0])?;
        }
        Ok(Some([env.vm.globals[0]; 3]))
    }),
};

/// `client_join_allowed` (`server/client.qc`): whether `self` may join
/// the game: not a saboteur (above 1) in team games, not once the map is
/// over, and with `g_maxplayers` only while fewer other real clients
/// play (or have a team); a refused real client is told the game is
/// full. Switched by `sv_rust_spectator`.
pub(super) const CLIENT_JOIN_ALLOWED: Rule = Rule {
    function: "client_join_allowed",
    cvar: "sv_rust_spectator",
    code: 0x2d446a6be9ac4037,
    parms: &[],
    returns: 1,
    fields: &["saboteur", "flags", "classname", "team"],
    globals: &["self", "team_teams", "map_finished", "g_maxplayers", "client_max_count"],
    calls: &["nextent", "vm_num_for_edict", "clienttype", "print_to"],
    strings: &["^1You may not join the game at this time.\n\nThe player limit reached maximum capacity.", ""],
    run: RuleRun::Acts(|env, _| {
        const SABOTEUR: usize = 0;
        const FLAGS: usize = 1;
        const CLASSNAME: usize = 2;
        const TEAM: usize = 3;
        const G_SELF: usize = 0;
        const G_TEAMS: usize = 1;
        const G_FINISHED: usize = 2;
        const G_MAX_PLAYERS: usize = 3;
        const G_MAX: usize = 4;
        const F_NEXT: usize = 0;
        const F_NUM: usize = 1;
        const F_CLIENTTYPE: usize = 2;
        const F_PRINT_TO: usize = 3;
        /// `CLIENTTYPE_REAL`, `PRINT_CENTER`.
        const CLIENTTYPE_REAL: f32 = 1.0;
        const PRINT_CENTER: f32 = 0.0;
        const FL_CLIENT: i32 = 8;
        let me = env.global(G_SELF);
        if env.global_float(G_TEAMS) > 1.0 && env.field_float(me, SABOTEUR)? > 1.0 {
            return Ok(float(0.0));
        }
        if env.global_true(G_FINISHED) {
            return Ok(float(0.0));
        }
        if !env.global_true(G_MAX_PLAYERS) {
            return Ok(float(1.0));
        }
        let mut playing = 0.0f32;
        let mut e = 0;
        loop {
            e = env.call(F_NEXT, &[ent(e)])?[0];
            if e == 0 || !(f32::from_bits(env.call(F_NUM, &[ent(e)])?[0]) <= env.global_float(G_MAX)) {
                break;
            }
            if bitand(env.field_float(e, FLAGS)?, FL_CLIENT) == 0.0 || f32::from_bits(env.call(F_CLIENTTYPE, &[ent(e)])?[0]) != CLIENTTYPE_REAL {
                continue;
            }
            if e != env.global(G_SELF) && (env.field_is(e, CLASSNAME, b"player")? || env.field_float(e, TEAM)? > 0.0) {
                playing += 1.0;
            }
        }
        if playing < env.global_float(G_MAX_PLAYERS) {
            return Ok(float(1.0));
        }
        let me = env.global(G_SELF);
        if f32::from_bits(env.call(F_CLIENTTYPE, &[ent(me)])?[0]) == CLIENTTYPE_REAL {
            let (text, empty) = (env.string(0), env.string(1));
            let me = env.global(G_SELF);
            env.call(F_PRINT_TO, &[ent(me), arg(PRINT_CENTER), text, empty, empty, empty])?;
        }
        Ok(float(0.0))
    }),
};

/// `team_teams_allowed` (`server/team.qc`): which teams `for_whom` may
/// join, in `team1` to `team4` (0 open, -1 closed; the `team*_bots`
/// counts reset): the map's teams (`at1`…`at4`); for a stacker, in team
/// games, only the teams with the fewest other stackers; with
/// `bot_vs_human` in two teams, bots and humans each on their own side
/// (bots blue when it is positive, red when negative). Switched by
/// `sv_rust_teams`.
pub(super) const TEAM_TEAMS_ALLOWED: Rule = Rule {
    function: "team_teams_allowed",
    cvar: "sv_rust_teams",
    code: 0x7ad3f5fa054436b0,
    parms: &[1],
    returns: 0,
    fields: &["stacker", "flags", "team"],
    globals: &[
        "team1",
        "team2",
        "team3",
        "team4",
        "team1_bots",
        "team2_bots",
        "team3_bots",
        "team4_bots",
        "at1",
        "at2",
        "at3",
        "at4",
        "COLOR_TEAM1",
        "COLOR_TEAM2",
        "COLOR_TEAM3",
        "COLOR_TEAM4",
        "team_teams",
        "bot_vs_human",
        "client_max_count",
    ],
    calls: &["clienttype", "nextent", "vm_num_for_edict"],
    strings: &[],
    run: RuleRun::Acts(|env, args| {
        use rexuiz_game::quakec::min;
        const STACKER: usize = 0;
        const FLAGS: usize = 1;
        const TEAM: usize = 2;
        const G_TEAM: usize = 0;
        const G_BOTS: usize = 4;
        const G_AT: usize = 8;
        const G_COLOR: usize = 12;
        const G_TEAMS: usize = 16;
        const G_BVH: usize = 17;
        const G_MAX: usize = 18;
        const F_CLIENTTYPE: usize = 0;
        const F_NEXT: usize = 1;
        const F_NUM: usize = 2;
        /// `CLIENTTYPE_BOT`.
        const CLIENTTYPE_BOT: f32 = 2.0;
        const FL_CLIENT: i32 = 8;
        let for_whom = args[0][0];
        for i in 0..4 {
            env.set_global_float(G_TEAM + i, -1.0);
            env.set_global_float(G_BOTS + i, 0.0);
        }
        for i in 0..4 {
            if env.global_true(G_AT + i) {
                env.set_global_float(G_TEAM + i, 0.0);
            }
        }
        let bvh_two = env.global_true(G_BVH) && env.global_float(G_TEAMS) == 2.0;
        if env.global_float(G_TEAMS) > 1.0 && for_whom != 0 && !bvh_two && env.field_true(for_whom, STACKER)? {
            let mut st = [0.0f32; 4];
            let mut e = 0;
            loop {
                e = env.call(F_NEXT, &[ent(e)])?[0];
                if e == 0 || !(f32::from_bits(env.call(F_NUM, &[ent(e)])?[0]) <= env.global_float(G_MAX)) {
                    break;
                }
                if bitand(env.field_float(e, FLAGS)?, FL_CLIENT) == 0.0 || !(env.field_float(e, TEAM)? > 0.0) || e == for_whom {
                    continue;
                }
                if env.field_true(e, STACKER)? {
                    let team = env.field_float(e, TEAM)?;
                    if let Some(i) = (0..4).find(|&i| team == env.global_float(G_COLOR + i)) {
                        st[i] += 1.0;
                    }
                }
            }
            let mut mst = st[0] + st[1] + st[2] + st[3];
            for (i, &n) in st.iter().enumerate() {
                if env.global_true(G_AT + i) {
                    mst = min(&[n, mst]);
                }
            }
            for (i, &n) in st.iter().enumerate() {
                if env.global_float(G_TEAM + i) == 0.0 && n > mst {
                    env.set_global_float(G_TEAM + i, -1.0);
                }
            }
        }
        if env.global_float(G_TEAM + 2) == -1.0 && env.global_float(G_TEAM + 3) == -1.0 && bvh_two && for_whom != 0 {
            let bot = f32::from_bits(env.call(F_CLIENTTYPE, &[ent(for_whom)])?[0]) == CLIENTTYPE_BOT;
            // Bots blue (team 2) when `bot_vs_human` is positive, red else.
            let (bots, humans) = if env.global_float(G_BVH) > 0.0 { (1, 0) } else { (0, 1) };
            if bot {
                for i in [3, 2, humans] {
                    env.set_global_float(G_TEAM + i, -1.0);
                }
            } else {
                env.set_global_float(G_TEAM + bots, -1.0);
            }
        }
        Ok(Some([env.vm.globals[0]; 3]))
    }),
};

/// `FLAG_SPAWNING`: an observer that asked to join, waiting for its
/// buttons to be released.
const FLAG_SPAWNING: i32 = 262144;

/// `spectator_observer_think` (`server/spectator.qc`): a free-flying
/// observer's frame. With a team in team games it spectates a teammate
/// at once (and runs the spectator's frame); else jump without a team
/// marks it to join, fire spectates the next player, and once the
/// buttons are released a marked observer joins. Switched by
/// `sv_rust_spectator`.
pub(super) const SPECTATOR_OBSERVER_THINK: Rule = Rule {
    function: "spectator_observer_think",
    cvar: "sv_rust_spectator",
    code: 0x0833dcde7f963c40,
    parms: &[],
    returns: 0,
    fields: &["team", "classname", "button2", "flags", "button0"],
    globals: &["self", "team_teams"],
    calls: &["spectator_spectate_next", "spectator_think", "plugin_spectator_init", "spectator_to_player"],
    strings: &["spectator"],
    run: RuleRun::Acts(|env, _| {
        const TEAM: usize = 0;
        const CLASSNAME: usize = 1;
        const JUMP: usize = 2;
        const FLAGS: usize = 3;
        const ATCK: usize = 4;
        const F_NEXT: usize = 0;
        const F_SPEC_THINK: usize = 1;
        const F_PLUGIN: usize = 2;
        const F_TO_PLAYER: usize = 3;
        let done = |env: &RuleEnv| Ok(Some([env.vm.globals[0]; 3]));
        let me = env.global(0);
        if env.field_float(me, TEAM)? > 0.0 && env.global_true(1) && f32::from_bits(env.call(F_NEXT, &[])?[0]) == 1.0 {
            let me = env.global(0);
            env.set_field(me, CLASSNAME, env.string(0)[0])?;
            env.call(F_SPEC_THINK, &[])?;
            env.call(F_PLUGIN, &[])?;
            return done(env);
        }
        let me = env.global(0);
        if env.field_true(me, JUMP)? && env.field_float(me, TEAM)? <= 0.0 {
            let flags = env.field_float(me, FLAGS)?;
            env.set_field_float(me, FLAGS, bitor(flags, FLAG_SPAWNING))?;
        } else if env.field_true(me, ATCK)? {
            if f32::from_bits(env.call(F_NEXT, &[])?[0]) == 1.0 {
                let me = env.global(0);
                env.set_field(me, CLASSNAME, env.string(0)[0])?;
                env.call(F_PLUGIN, &[])?;
            }
        } else if bitand(env.field_float(me, FLAGS)?, FLAG_SPAWNING) != 0.0 {
            let flags = env.field_float(me, FLAGS)?;
            env.set_field_float(me, FLAGS, bitand(flags, !FLAG_SPAWNING))?;
            env.call(F_TO_PLAYER, &[])?;
        }
        done(env)
    }),
};

/// `spectator_player_think` (`server/spectator.qc`): a player watching
/// another through its eyes (not itself, nor a thing that is no
/// client): fire (pressed anew) moves to the next player, or stops
/// watching when none; jump stops; else it keeps following (stopping
/// when it cannot). A changed watched player is passed to the modes;
/// `delay` keeps the fire button. Switched by `sv_rust_spectator`.
pub(super) const SPECTATOR_PLAYER_THINK: Rule = Rule {
    function: "spectator_player_think",
    cvar: "sv_rust_spectator",
    code: 0xf77ceb0ba4871b9e,
    parms: &[],
    returns: 0,
    fields: &["clientcamera", "enemy", "button0", "delay", "button2"],
    globals: &["self"],
    calls: &["clienttype", "spectator_spectate_next", "spectator_player_stop", "plugin_spectator_init", "spectator_update"],
    strings: &[],
    run: RuleRun::Acts(|env, _| {
        const CAMERA: usize = 0;
        const ENEMY: usize = 1;
        const ATCK: usize = 2;
        const DELAY: usize = 3;
        const JUMP: usize = 4;
        const F_CLIENTTYPE: usize = 0;
        const F_NEXT: usize = 1;
        const F_STOP: usize = 2;
        const F_PLUGIN: usize = 3;
        const F_UPDATE: usize = 4;
        /// `CLIENTTYPE_NOTACLIENT`.
        const CLIENTTYPE_NOTACLIENT: f32 = 3.0;
        let done = |env: &RuleEnv| Ok(Some([env.vm.globals[0]; 3]));
        let me = env.global(0);
        let camera = env.field(me, CAMERA)?;
        if camera == me || f32::from_bits(env.call(F_CLIENTTYPE, &[ent(camera)])?[0]) == CLIENTTYPE_NOTACLIENT {
            return done(env);
        }
        let me = env.global(0);
        let old_enemy = env.field(me, ENEMY)?;
        if env.field_true(me, ATCK)? && !env.field_true(me, DELAY)? {
            if f32::from_bits(env.call(F_NEXT, &[])?[0]) != 1.0 {
                env.call(F_STOP, &[])?;
            }
        } else if env.field_true(me, JUMP)? || !Vm::truth(env.call(F_UPDATE, &[])?[0]) {
            env.call(F_STOP, &[])?;
        }
        let me = env.global(0);
        if env.field(me, ENEMY)? != old_enemy {
            env.call(F_PLUGIN, &[])?;
        }
        let me = env.global(0);
        env.set_field(me, DELAY, env.field(me, ATCK)?)?;
        done(env)
    }),
};

/// `team_fast_switch_allowed` (`server/team.qc`): with the team note
/// (`team_note.cnt`, a bit per team marking the teams with too many
/// players), whether `plr` may switch to `targetteam` without dying:
/// never into a crowded team; else the bit of `plr`'s team when it
/// leaves a crowded one, 0 otherwise. Switched by `sv_rust_teams`.
pub(super) const TEAM_FAST_SWITCH_ALLOWED: Rule = Rule {
    function: "team_fast_switch_allowed",
    cvar: "sv_rust_teams",
    code: 0x6a40cb71c046f942,
    parms: &[1, 1],
    returns: 1,
    fields: &["cnt", "team"],
    globals: &["team_note", "COLOR_TEAM1", "COLOR_TEAM2", "COLOR_TEAM3", "COLOR_TEAM4"],
    calls: &[],
    strings: &[],
    run: RuleRun::Acts(|env, args| {
        let (plr, target) = (args[0][0], f32::from_bits(args[1][0]));
        let note = env.global(0);
        if note == 0 {
            return Ok(float(0.0));
        }
        let bit = |env: &RuleEnv, team: f32| (0..4).find(|&i| team == env.global_float(1 + i)).map(|i| 1 << i);
        if let Some(b) = bit(env, target)
            && bitand(env.field_float(note, 0)?, b) != 0.0
        {
            return Ok(float(0.0));
        }
        if let Some(b) = bit(env, env.field_float(plr, 1)?) {
            return Ok(float(bitand(env.field_float(note, 0)?, b)));
        }
        Ok(float(0.0))
    }),
};

/// `timeout_text` (`server/timeout.qc`): the timeout's status line: the
/// seconds before it begins (one more with `addOneSecond` 1), or before
/// it ends (one more with any `addOneSecond`; nothing once none is
/// left); nothing without a timeout. Switched by `sv_rust_timeout`.
pub(super) const TIMEOUT_TEXT: Rule = Rule {
    function: "timeout_text",
    cvar: "sv_rust_timeout",
    code: 0xd66eb9a58344f8a1,
    parms: &[1],
    returns: 1,
    fields: &[],
    globals: &["timeout_status", "timeout_remaining_leadtime", "timeout_remaining_time"],
    calls: &["vm_ftos", "vm_strcat"],
    strings: &["Timeout begins in ", " seconds!\n", "Timeout ends in ", ""],
    run: RuleRun::Acts(|env, args| {
        let add = f32::from_bits(args[0][0]);
        let text = |env: &mut RuleEnv, head: usize, n: f32| -> anyhow::Result<[u32; 3]> {
            let n = env.call(0, &[arg(n)])?;
            let (head, tail) = (env.string(head), env.string(1));
            env.call(1, &[head, n, tail])
        };
        let status = env.global_float(0);
        if status == 1.0 {
            let lead = env.global_float(1);
            let n = if add == 1.0 { lead + 1.0 } else { lead };
            return Ok(Some([text(env, 0, n)?[0], 0, 0]));
        }
        if status == 2.0 {
            let left = env.global_float(2);
            let n = if add != 0.0 { left + 1.0 } else { left };
            let s = text(env, 2, n)?[0];
            // The QuakeC adds the second again for the test.
            let shown = if add != 0.0 { env.global_float(2) + 1.0 } else { env.global_float(2) };
            return Ok(Some([if shown > 0.0 { s } else { env.string(3)[0] }, 0, 0]));
        }
        Ok(Some(env.string(3)))
    }),
};

/// `player_sound_load` (`server/player/sound.qc`): player `self`'s sound
/// samples read from sounds file `f` (0 when it cannot be opened, else
/// 1): each line of three words names a player sound or voice message
/// and its sample and count, kept (zoned) in its field; the fixed voice
/// messages only from the `first` file. Switched by `sv_rust_sound`.
pub(super) const PLAYER_SOUND_LOAD: Rule = Rule {
    function: "player_sound_load",
    cvar: "sv_rust_sound",
    code: 0x898784209368d48b,
    parms: &[1, 1],
    returns: 1,
    fields: &[],
    globals: &["self", "player_voice_message_sample_not_found", "player_voice_message_sample_fixed"],
    calls: &[
        "fopen",
        "fgets",
        "tokenize_console",
        "argv",
        "player_sound_sample_field",
        "player_voice_message_sample_field",
        "str_unzone_ifneeded",
        "vm_strcat",
        "str_zone_ifneeded",
        "fclose",
    ],
    strings: &[" "],
    run: RuleRun::Acts(|env, args| {
        const G_SELF: usize = 0;
        const G_NOT_FOUND: usize = 1;
        const G_FIXED: usize = 2;
        const F_FOPEN: usize = 0;
        const F_FGETS: usize = 1;
        const F_TOKENIZE: usize = 2;
        const F_ARGV: usize = 3;
        const F_SAMPLE_FIELD: usize = 4;
        const F_VOICE_FIELD: usize = 5;
        const F_UNZONE: usize = 6;
        const F_STRCAT: usize = 7;
        const F_ZONE: usize = 8;
        const F_FCLOSE: usize = 9;
        /// `FILE_READ`.
        const FILE_READ: f32 = 0.0;
        let (f, first) = (args[0], args[1][0]);
        let fh = env.call(F_FOPEN, &[f, arg(FILE_READ)])?;
        if f32::from_bits(fh[0]) < 0.0 {
            return Ok(float(0.0));
        }
        loop {
            let s = env.call(F_FGETS, &[fh])?;
            if s[0] == 0 {
                break;
            }
            if f32::from_bits(env.call(F_TOKENIZE, &[s])?[0]) != 3.0 {
                continue;
            }
            let name = env.call(F_ARGV, &[arg(0.0)])?;
            let mut field = env.call(F_SAMPLE_FIELD, &[name])?[0];
            if env.global_true(G_NOT_FOUND) {
                let name = env.call(F_ARGV, &[arg(0.0)])?;
                field = env.call(F_VOICE_FIELD, &[name])?[0];
            }
            if env.global_true(G_NOT_FOUND) {
                continue;
            }
            if env.global_true(G_FIXED) && !Vm::truth(first) {
                continue;
            }
            let me = env.global(G_SELF);
            let old = env.field_by_ofs(me, field)?.ok_or_else(|| anyhow::anyhow!("sample field past the fields"))?;
            if old != 0 {
                env.call(F_UNZONE, &[[old, 0, 0]])?;
            }
            let sample = env.call(F_ARGV, &[arg(1.0)])?;
            let count = env.call(F_ARGV, &[arg(2.0)])?;
            let space = env.string(0);
            let text = env.call(F_STRCAT, &[sample, space, count])?;
            let kept = env.call(F_ZONE, &[text])?[0];
            let me = env.global(G_SELF);
            env.set_field_by_ofs(me, field, kept)?;
        }
        env.call(F_FCLOSE, &[fh])?;
        Ok(float(1.0))
    }),
};

/// `player_info_attach` (`server/player/info.qc`): player `self`'s info
/// entity for the clients' radars and overlays, spawned, linked for
/// sending with its own customizer and frame; with `rm_active` also its
/// spectator list note. Returns the entity. Switched by
/// `sv_rust_player_info`.
pub(super) const PLAYER_INFO_ATTACH: Rule = Rule {
    function: "player_info_attach",
    cvar: "sv_rust_player_info",
    code: 0xde65da79b21942da,
    parms: &[],
    returns: 1,
    fields: &["entcs", "classname", "cnt", "owner", "think", "nextthink", "customizeentityforclient", "weaponentity"],
    globals: &["self", "time", "rm_active"],
    calls: &[
        "spawn",
        "player_info_think",
        "net_link_entity",
        "player_info_send",
        "player_info_customize",
        "player_info_spec_message",
        "note_new",
        "player_info_spec_customize",
    ],
    strings: &["player_info"],
    run: RuleRun::Acts(|env, _| {
        const ENTCS: usize = 0;
        const CLASSNAME: usize = 1;
        const CNT: usize = 2;
        const OWNER: usize = 3;
        const THINK: usize = 4;
        const NEXTTHINK: usize = 5;
        const CUSTOMIZE: usize = 6;
        const WEAPONENTITY: usize = 7;
        const F_SPAWN: usize = 0;
        const F_THINK: usize = 1;
        const F_LINK: usize = 2;
        const F_SEND: usize = 3;
        const F_CUSTOMIZE: usize = 4;
        const F_SPEC_MESSAGE: usize = 5;
        const F_NOTE_NEW: usize = 6;
        const F_SPEC_CUSTOMIZE: usize = 7;
        let e = env.call(F_SPAWN, &[])?[0];
        let me = env.global(0);
        env.set_field(me, ENTCS, e)?;
        env.set_field(e, CLASSNAME, env.string(0)[0])?;
        env.set_field_float(e, CNT, 1.0)?;
        env.set_field(e, OWNER, me)?;
        env.set_field(e, THINK, env.function(F_THINK))?;
        env.set_field_float(e, NEXTTHINK, env.global_float(1))?;
        let send = env.function(F_SEND);
        env.call(F_LINK, &[ent(e), arg(0.0), arg(0.0), [send, 0, 0]])?;
        env.set_field(e, CUSTOMIZE, env.function(F_CUSTOMIZE))?;
        if env.global_true(2) {
            let message = env.function(F_SPEC_MESSAGE);
            let note = env.call(F_NOTE_NEW, &[[message, 0, 0]])?[0];
            env.set_field(e, WEAPONENTITY, note)?;
            let note = env.field(e, WEAPONENTITY)?;
            env.set_field(note, OWNER, env.global(0))?;
            let note = env.field(e, WEAPONENTITY)?;
            env.set_field(note, CUSTOMIZE, env.function(F_SPEC_CUSTOMIZE))?;
        }
        Ok(Some([e, 0, 0]))
    }),
};

/// `ready_count` (`server/ready.qc`): the real players counted in
/// `ready_wait`, those who said `ready` in `ready_ready`; the nagger
/// updated, and the match restarted once at least one and all are
/// ready. Switched by `sv_rust_ready`.
pub(super) const READY_COUNT: Rule = Rule {
    function: "ready_count",
    cvar: "sv_rust_ready",
    code: 0xc9aef1a65cb9c8f2,
    parms: &[],
    returns: 0,
    fields: &["flags", "classname", "ready"],
    globals: &["ready_ready", "ready_wait", "client_max_count"],
    calls: &["nextent", "vm_num_for_edict", "clienttype", "ready_nagger_counted", "ready_restart"],
    strings: &[],
    run: RuleRun::Acts(|env, _| {
        const FLAGS: usize = 0;
        const CLASSNAME: usize = 1;
        const READY: usize = 2;
        const G_READY: usize = 0;
        const G_WAIT: usize = 1;
        const G_MAX: usize = 2;
        /// `CLIENTTYPE_REAL`.
        const CLIENTTYPE_REAL: f32 = 1.0;
        const FL_CLIENT: i32 = 8;
        env.set_global_float(G_WAIT, 0.0);
        env.set_global_float(G_READY, 0.0);
        let mut e = 0;
        loop {
            e = env.call(0, &[ent(e)])?[0];
            if e == 0 || !(f32::from_bits(env.call(1, &[ent(e)])?[0]) <= env.global_float(G_MAX)) {
                break;
            }
            if bitand(env.field_float(e, FLAGS)?, FL_CLIENT) == 0.0
                || f32::from_bits(env.call(2, &[ent(e)])?[0]) != CLIENTTYPE_REAL
                || !env.field_is(e, CLASSNAME, b"player")?
            {
                continue;
            }
            env.set_global_float(G_WAIT, env.global_float(G_WAIT) + 1.0);
            if env.field_true(e, READY)? {
                env.set_global_float(G_READY, env.global_float(G_READY) + 1.0);
            }
        }
        env.call(3, &[])?;
        if env.global_true(G_READY) && env.global_float(G_READY) == env.global_float(G_WAIT) {
            env.call(4, &[])?;
        }
        Ok(Some([env.vm.globals[0]; 3]))
    }),
};

/// `team_next` (`server/team.qc`): the map's next team after `t` in the
/// order red, blue, yellow, pink and around (any other value starts at
/// red), or `t` when no other team is open. Switched by `sv_rust_teams`.
pub(super) const TEAM_NEXT: Rule = Rule {
    function: "team_next",
    cvar: "sv_rust_teams",
    code: 0x5a3d48667ab4ee5d,
    parms: &[1],
    returns: 1,
    fields: &[],
    globals: &["COLOR_TEAM1", "COLOR_TEAM2", "COLOR_TEAM3", "COLOR_TEAM4", "at1", "at2", "at3", "at4"],
    calls: &[],
    strings: &[],
    run: RuleRun::Acts(|env, args| {
        let t = f32::from_bits(args[0][0]);
        // The team index after which the search starts: 3 (pink) for
        // any value that is not red, blue or yellow.
        let from = (0..3).find(|&i| t == env.global_float(i)).unwrap_or(3);
        for k in 1..4 {
            let i = (from + k) % 4;
            if env.global_true(4 + i) {
                return Ok(Some([env.global(i), 0, 0]));
            }
        }
        Ok(Some([args[0][0], 0, 0]))
    }),
};

/// `player_body_spawn` (`server/player/body.qc`): player `self`'s body
/// entity spawned, with its customizer and download reset, attached to
/// base `bb`; without one a new invisible base is made at the player
/// (its effects and size, culled as a player). Then its chat bubble.
/// Switched by `sv_rust_body`.
pub(super) const PLAYER_BODY_SPAWN: Rule = Rule {
    function: "player_body_spawn",
    cvar: "sv_rust_body",
    code: 0x24f7605c65d13ea5,
    parms: &[1],
    returns: 0,
    fields: &["body", "customizeentityforclient", "dlc_reset", "owner", "origin", "effects", "mins", "maxs", "culltracemode"],
    globals: &["self"],
    calls: &[
        "spawn",
        "player_body_customize",
        "player_body_dlc_reset",
        "setattachment",
        "chat_bubble_spawn",
        "player_body_base_customize",
        "setorigin",
        "setsize",
        "setmodel",
    ],
    strings: &["", "null"],
    run: RuleRun::Acts(|env, args| {
        const BODY: usize = 0;
        const CUSTOMIZE: usize = 1;
        const DLC_RESET: usize = 2;
        const OWNER: usize = 3;
        const ORIGIN: usize = 4;
        const EFFECTS: usize = 5;
        const MINS: usize = 6;
        const MAXS: usize = 7;
        const CULLTRACEMODE: usize = 8;
        const F_SPAWN: usize = 0;
        const F_CUSTOMIZE: usize = 1;
        const F_DLC_RESET: usize = 2;
        const F_ATTACH: usize = 3;
        const F_BUBBLE: usize = 4;
        const F_BASE_CUSTOMIZE: usize = 5;
        const F_SETORIGIN: usize = 6;
        const F_SETSIZE: usize = 7;
        const F_SETMODEL: usize = 8;
        /// `CULLTRACEMODE_PLAYER`.
        const CULLTRACEMODE_PLAYER: f32 = 1.0;
        let mut bb = args[0][0];
        let body = env.call(F_SPAWN, &[])?[0];
        let me = env.global(0);
        env.set_field(me, BODY, body)?;
        let body = env.field(me, BODY)?;
        env.set_field(body, CUSTOMIZE, env.function(F_CUSTOMIZE))?;
        let body = env.field(me, BODY)?;
        env.set_field(body, DLC_RESET, env.function(F_DLC_RESET))?;
        if bb == 0 {
            bb = env.call(F_SPAWN, &[])?[0];
            let me = env.global(0);
            env.set_field(bb, OWNER, me)?;
            env.set_field(bb, CUSTOMIZE, env.function(F_BASE_CUSTOMIZE))?;
            let origin = env.field_vector(me, ORIGIN)?;
            env.call(F_SETORIGIN, &[ent(bb), origin])?;
            let me = env.global(0);
            env.set_field(bb, EFFECTS, env.field(me, EFFECTS)?)?;
            let (mins, maxs) = (env.field_vector(me, MINS)?, env.field_vector(me, MAXS)?);
            env.call(F_SETSIZE, &[ent(bb), mins, maxs])?;
            let null = env.string(1);
            env.call(F_SETMODEL, &[ent(bb), null])?;
            env.set_field_float(bb, CULLTRACEMODE, CULLTRACEMODE_PLAYER)?;
        }
        let me = env.global(0);
        let body = env.field(me, BODY)?;
        env.set_field(body, BODY, bb)?;
        let body = env.field(me, BODY)?;
        let empty = env.string(0);
        env.call(F_ATTACH, &[ent(body), ent(bb), empty])?;
        let me = env.global(0);
        let body = env.field(me, BODY)?;
        env.set_field(body, OWNER, me)?;
        env.call(F_BUBBLE, &[])?;
        Ok(Some([env.vm.globals[0]; 3]))
    }),
};

/// `player_body_remove` (`server/player/body.qc`): player `self`'s body
/// removed with its base (its voice and pain sounds stopped first) and
/// guns, the link cleared. Switched by `sv_rust_body`.
pub(super) const PLAYER_BODY_REMOVE: Rule = Rule {
    function: "player_body_remove",
    cvar: "sv_rust_body",
    code: 0x2720f6f3504b7191,
    parms: &[],
    returns: 0,
    fields: &["body", "exteriorweaponentity", "weaponentity"],
    globals: &["self"],
    calls: &["sound_stop", "remove"],
    strings: &[],
    run: RuleRun::Acts(|env, _| {
        const BODY: usize = 0;
        /// `CHAN_VOICE`, `CHAN_PAIN`.
        const CHAN_VOICE: f32 = 2.0;
        const CHAN_PAIN: f32 = 6.0;
        let me = env.global(0);
        if env.field(me, BODY)? != 0 {
            for chan in [CHAN_VOICE, CHAN_PAIN] {
                let me = env.global(0);
                let base = env.field(env.field(me, BODY)?, BODY)?;
                env.call(0, &[ent(base), arg(chan)])?;
            }
            let me = env.global(0);
            let base = env.field(env.field(me, BODY)?, BODY)?;
            env.call(1, &[ent(base)])?;
            for k in [1, 2] {
                let me = env.global(0);
                let gun = env.field(env.field(me, BODY)?, k)?;
                if gun != 0 {
                    env.call(1, &[ent(gun)])?;
                }
            }
            let me = env.global(0);
            let body = env.field(me, BODY)?;
            env.call(1, &[ent(body)])?;
            let me = env.global(0);
            env.set_field(me, BODY, 0)?;
        }
        Ok(Some([env.vm.globals[0]; 3]))
    }),
};

/// `item_drop_to_floor` (`server/item.qc`): item `self` dropped straight
/// down (4096 units at most) onto the floor; on a static surface it no
/// longer moves, else it keeps that spot as its spawn origin. Then its
/// bot waypoint. Switched by `sv_rust_items`.
pub(super) const ITEM_DROP_TO_FLOOR: Rule = Rule {
    function: "item_drop_to_floor",
    cvar: "sv_rust_items",
    code: 0xcf96bbf851041fe0,
    parms: &[],
    returns: 0,
    fields: &["origin", "mins", "maxs", "movetype", "spawnorigin"],
    globals: &["self", "trace_endpos", "trace_fraction", "trace_ent"],
    calls: &["vm_tracebox", "setorigin", "waypoint_spawnforitem"],
    strings: &[],
    run: RuleRun::Acts(|env, _| {
        const ORIGIN: usize = 0;
        const MINS: usize = 1;
        const MAXS: usize = 2;
        const MOVETYPE: usize = 3;
        const SPAWNORIGIN: usize = 4;
        /// `TRACE_MOVE_NOMONSTERS`, `MOVETYPE_NONE`.
        const TRACE_MOVE_NOMONSTERS: f32 = 1.0;
        const MOVETYPE_NONE: f32 = 0.0;
        let me = env.global(0);
        let (origin, mins, maxs) = (env.field_vector(me, ORIGIN)?, env.field_vector(me, MINS)?, env.field_vector(me, MAXS)?);
        let below = sub(env.field_vec(me, ORIGIN)?, [0.0, 0.0, 4096.0]);
        env.call(0, &[origin, mins, maxs, vec3(below), arg(TRACE_MOVE_NOMONSTERS), ent(me)])?;
        let me = env.global(0);
        let end = env.global_vec(1);
        env.call(1, &[ent(me), vec3(end)])?;
        let me = env.global(0);
        if env.global_float(2) < 1.0 && env.global(3) == 0 {
            env.set_field_float(me, MOVETYPE, MOVETYPE_NONE)?;
        } else {
            env.set_field_vec(me, SPAWNORIGIN, env.field_vec(me, ORIGIN)?)?;
        }
        env.call(2, &[ent(me)])?;
        Ok(Some([env.vm.globals[0]; 3]))
    }),
};

/// `chat_message_forbidden` (`server/chat.qc`): whether message `m` of
/// `source`, its colours dropped and lowered, holds one of the words of
/// `g_chat_forbidden_words` (the first found is printed on the server
/// console). Switched by `sv_rust_chat`.
pub(super) const CHAT_MESSAGE_FORBIDDEN: Rule = Rule {
    function: "chat_message_forbidden",
    cvar: "sv_rust_chat",
    code: 0xc83ec12c95af7c04,
    parms: &[1, 1],
    returns: 1,
    fields: &["netname"],
    globals: &["g_chat_forbidden_words"],
    calls: &["str_car", "str_cdr", "vm_strdecolorize", "vm_strtolower", "vm_strstrofs", "print"],
    strings: &["", "^7 said forbidden word ", "^7\n"],
    run: RuleRun::Acts(|env, args| {
        let (source, m) = (args[0][0], args[1]);
        let is_empty = |env: &RuleEnv, s: u32| env.vm.string(s as i32).is_empty();
        let words = env.global(0);
        if !is_empty(env, words) {
            let mut s2 = [words, 0, 0];
            while !is_empty(env, s2[0]) {
                let s1 = env.call(0, &[s2])?;
                if !is_empty(env, s1[0]) {
                    let plain = env.call(2, &[m])?;
                    let lower = env.call(3, &[plain])?;
                    if f32::from_bits(env.call(4, &[lower, s1, arg(0.0)])?[0]) >= 0.0 {
                        let name = [env.field(source, 0)?, 0, 0];
                        let (said, end) = (env.string(1), env.string(2));
                        env.call(5, &[name, said, s1, end])?;
                        return Ok(float(1.0));
                    }
                }
                s2 = env.call(1, &[s2])?;
            }
        }
        Ok(float(0.0))
    }),
};

/// `ready_nagger_send` (`server/ready.qc`): the ready nagger sent to a
/// client: whether anyone is ready, then while someone is, a byte per
/// eight client slots with a bit set for each slot not waited for (no
/// real client, or ready). Returns 1. Switched by `sv_rust_ready`.
pub(super) const READY_NAGGER_SEND: Rule = Rule {
    function: "ready_nagger_send",
    cvar: "sv_rust_ready",
    code: 0xf664e6da48a81ba3,
    parms: &[1, 1],
    returns: 1,
    fields: &["ready"],
    globals: &["ready_ready", "client_max_count"],
    calls: &["vm_WriteByte", "vm_edict_num", "clienttype", "nextent"],
    strings: &[],
    run: RuleRun::Acts(|env, _| {
        /// `MSG_ENTITY`, `NET_CSQC_NAGGER`, `CLIENTTYPE_REAL`.
        const MSG_ENTITY: f32 = 5.0;
        const NET_CSQC_NAGGER: f32 = 8.0;
        const CLIENTTYPE_REAL: f32 = 1.0;
        env.call(0, &[arg(MSG_ENTITY), arg(NET_CSQC_NAGGER)])?;
        let nags = if env.global_true(0) { 1.0 } else { 0.0 };
        env.call(0, &[arg(MSG_ENTITY), arg(nags)])?;
        if nags != 0.0 {
            let mut i = 1.0f32;
            while i <= env.global_float(1) {
                let mut f = 0.0f32;
                let mut e = env.call(1, &[arg(i)])?[0];
                let mut b = 1.0f32;
                while b < 256.0 {
                    let waited = f32::from_bits(env.call(2, &[ent(e)])?[0]) == CLIENTTYPE_REAL && !env.field_true(e, 0)?;
                    if !waited {
                        f = bitor(f, b as i32);
                    }
                    b *= 2.0;
                    e = env.call(3, &[ent(e)])?[0];
                }
                env.call(0, &[arg(MSG_ENTITY), arg(f)])?;
                i += 8.0;
            }
        }
        Ok(float(1.0))
    }),
};

/// `client_mute_ifneeded` (`server/client.qc`): client `self` muted (and
/// its voice chat set up again) for each `sv_player_mute_namepattern<i>`
/// pattern, numbered from 0 to the first empty one, found in its name
/// `_name` without colours; each match printed on the server console.
/// Switched by `sv_rust_chat`.
pub(super) const CLIENT_MUTE_IFNEEDED: Rule = Rule {
    function: "client_mute_ifneeded",
    cvar: "sv_rust_chat",
    code: 0xd7a0c517da148b7d,
    parms: &[1],
    returns: 0,
    fields: &["muted"],
    globals: &["self"],
    calls: &["vm_ftos", "vm_strcat", "cvar_string", "vm_strdecolorize", "vm_strstrofs", "print", "voip_setup"],
    strings: &["sv_player_mute_namepattern", "", " muted with pattern ", "\n"],
    run: RuleRun::Acts(|env, args| {
        let name = args[0];
        let mut i = 0.0f32;
        loop {
            let n = env.call(0, &[arg(i)])?;
            let head = env.string(0);
            let cvar = env.call(1, &[head, n])?;
            let s = env.call(2, &[cvar])?;
            if env.vm.string(s[0] as i32).is_empty() {
                break;
            }
            let plain = env.call(3, &[name])?;
            if f32::from_bits(env.call(4, &[plain, s, arg(0.0)])?[0]) >= 0.0 {
                let (with, end) = (env.string(2), env.string(3));
                env.call(5, &[name, with, s, end])?;
                let me = env.global(0);
                env.set_field_float(me, 0, 1.0)?;
                env.call(6, &[ent(me)])?;
            }
            i += 1.0;
        }
        Ok(Some([env.vm.globals[0]; 3]))
    }),
};

/// `weapon_model_spawn` (`server/weapon/model.qc`): player `self`'s gun
/// entities: the view model (ready, seen by its akimbo owner, its frame
/// and customizer) and the model others see on its body, both thinking
/// from this frame. Switched by `sv_rust_weapon_model`.
pub(super) const WEAPON_MODEL_SPAWN: Rule = Rule {
    function: "weapon_model_spawn",
    cvar: "sv_rust_weapon_model",
    code: 0x50ae971bb05f3d1e,
    parms: &[],
    returns: 0,
    fields: &[
        "weaponentity",
        "classname",
        "solid",
        "owner",
        "state",
        "realowner",
        "angles",
        "viewmodelforclient",
        "flags",
        "think",
        "customizeentityforclient",
        "nextthink",
        "exteriorweaponentity",
    ],
    globals: &["self", "time"],
    calls: &[
        "spawn",
        "akimbo_owner",
        "setmodel",
        "setorigin",
        "weapon_model_think",
        "weapon_model_customize",
        "weapon_model_exterior_think",
        "weapon_model_exterior_customize",
    ],
    strings: &["weaponentity", "", "exteriorweaponentity"],
    run: RuleRun::Acts(|env, _| {
        const WEAPONENTITY: usize = 0;
        const CLASSNAME: usize = 1;
        const SOLID: usize = 2;
        const OWNER: usize = 3;
        const STATE: usize = 4;
        const REALOWNER: usize = 5;
        const ANGLES: usize = 6;
        const VIEWMODELFORCLIENT: usize = 7;
        const FLAGS: usize = 8;
        const THINK: usize = 9;
        const CUSTOMIZE: usize = 10;
        const NEXTTHINK: usize = 11;
        const EXTERIOR: usize = 12;
        const F_SPAWN: usize = 0;
        const F_AKIMBO_OWNER: usize = 1;
        const F_SETMODEL: usize = 2;
        const F_SETORIGIN: usize = 3;
        const F_THINK: usize = 4;
        const F_CUSTOMIZE: usize = 5;
        const F_EXT_THINK: usize = 6;
        const F_EXT_CUSTOMIZE: usize = 7;
        /// `SOLID_NOT`, `WEAPON_STATE_READY`.
        const SOLID_NOT: f32 = 0.0;
        const WEAPON_STATE_READY: f32 = 4.0;
        let me = env.global(0);
        // `self.<k>` after `spawn` and the calls, read again each time.
        let gun = |env: &RuleEnv, k: usize| -> anyhow::Result<u32> { env.field(env.global(0), k) };
        let w = env.call(F_SPAWN, &[])?[0];
        env.set_field(me, WEAPONENTITY, w)?;
        env.set_field(gun(env, WEAPONENTITY)?, CLASSNAME, env.string(0)[0])?;
        env.set_field_float(gun(env, WEAPONENTITY)?, SOLID, SOLID_NOT)?;
        env.set_field(gun(env, WEAPONENTITY)?, OWNER, me)?;
        env.set_field_float(gun(env, WEAPONENTITY)?, STATE, WEAPON_STATE_READY)?;
        let w = gun(env, WEAPONENTITY)?;
        let real = env.call(F_AKIMBO_OWNER, &[ent(me)])?[0];
        env.set_field(w, REALOWNER, real)?;
        let w = gun(env, WEAPONENTITY)?;
        let empty = env.string(1);
        env.call(F_SETMODEL, &[ent(w), empty])?;
        let w = gun(env, WEAPONENTITY)?;
        env.call(F_SETORIGIN, &[ent(w), [0; 3]])?;
        env.set_field_vec(gun(env, WEAPONENTITY)?, ANGLES, [0.0; 3])?;
        let w = gun(env, WEAPONENTITY)?;
        let me = env.global(0);
        let real = env.call(F_AKIMBO_OWNER, &[ent(me)])?[0];
        env.set_field(w, VIEWMODELFORCLIENT, real)?;
        env.set_field_float(gun(env, WEAPONENTITY)?, FLAGS, 0.0)?;
        env.set_field(gun(env, WEAPONENTITY)?, THINK, env.function(F_THINK))?;
        env.set_field(gun(env, WEAPONENTITY)?, CUSTOMIZE, env.function(F_CUSTOMIZE))?;
        env.set_field_float(gun(env, WEAPONENTITY)?, NEXTTHINK, env.global_float(1))?;
        let x = env.call(F_SPAWN, &[])?[0];
        let me = env.global(0);
        env.set_field(me, EXTERIOR, x)?;
        env.set_field(gun(env, EXTERIOR)?, CLASSNAME, env.string(2)[0])?;
        env.set_field_float(gun(env, EXTERIOR)?, SOLID, SOLID_NOT)?;
        let x = gun(env, EXTERIOR)?;
        env.set_field(x, EXTERIOR, gun(env, EXTERIOR)?)?;
        env.set_field(gun(env, EXTERIOR)?, OWNER, me)?;
        let x = gun(env, EXTERIOR)?;
        let real = env.call(F_AKIMBO_OWNER, &[ent(me)])?[0];
        env.set_field(x, REALOWNER, real)?;
        let x = gun(env, EXTERIOR)?;
        env.call(F_SETORIGIN, &[ent(x), [0; 3]])?;
        env.set_field_vec(gun(env, EXTERIOR)?, ANGLES, [0.0; 3])?;
        env.set_field(gun(env, EXTERIOR)?, THINK, env.function(F_EXT_THINK))?;
        env.set_field(gun(env, EXTERIOR)?, CUSTOMIZE, env.function(F_EXT_CUSTOMIZE))?;
        env.set_field_float(gun(env, EXTERIOR)?, NEXTTHINK, env.global_float(1))?;
        Ok(Some([env.vm.globals[0]; 3]))
    }),
};

/// `weapon_model_attach_to_player` (`server/weapon/model.qc`): gun model
/// `w` attached to player `p`'s body (or its gun when it has one): at
/// its weapon tag (moved 20 units aside for `a`); for an akimbo left gun
/// (`a` 2 with a left-hand angle) at its left hand, turned that way;
/// else at its right hand (moved 20 units for `a` 2, 10 for other `a`).
/// Switched by `sv_rust_weapon_model`.
pub(super) const WEAPON_MODEL_ATTACH_TO_PLAYER: Rule = Rule {
    function: "weapon_model_attach_to_player",
    cvar: "sv_rust_weapon_model",
    code: 0x18820c72299dd33a,
    parms: &[1, 1, 1],
    returns: 0,
    fields: &["body", "weaponentity", "akimbo_use_left_hand", "angles"],
    globals: &[],
    calls: &["gettagindex", "setattachment", "setorigin"],
    strings: &["tag_weapon", "bip01 l hand", "hand_L", "bip01 r hand"],
    run: RuleRun::Acts(|env, args| {
        const BODY: usize = 0;
        const WEAPONENTITY: usize = 1;
        const LEFT_HAND: usize = 2;
        const ANGLES: usize = 3;
        let (w, p, a) = (args[0][0], args[1][0], f32::from_bits(args[2][0]));
        let a_set = Vm::truth(args[2][0]);
        let done = |env: &RuleEnv| Ok(Some([env.vm.globals[0]; 3]));
        let body = env.field(p, BODY)?;
        let b = match env.field(body, WEAPONENTITY)? {
            0 => env.field(p, BODY)?,
            g => g,
        };
        let has_tag = |env: &mut RuleEnv, k: usize| -> anyhow::Result<bool> {
            let tag = env.string(k);
            Ok(Vm::truth(env.call(0, &[ent(b), tag])?[0]))
        };
        let attach = |env: &mut RuleEnv, k: usize| -> anyhow::Result<()> {
            let tag = env.string(k);
            env.call(1, &[ent(w), ent(b), tag])?;
            Ok(())
        };
        if has_tag(env, 0)? {
            attach(env, 0)?;
            if a_set {
                env.call(2, &[ent(w), vec3([0.0, 20.0, 0.0])])?;
            }
            return done(env);
        }
        let left = env.field_vec(p, LEFT_HAND)?;
        if a == 2.0 && left.iter().any(|&c| c != 0.0) {
            if has_tag(env, 1)? {
                attach(env, 1)?;
            } else if has_tag(env, 2)? {
                attach(env, 2)?;
            }
            env.set_field_vec(w, ANGLES, env.field_vec(p, LEFT_HAND)?)?;
            return done(env);
        }
        attach(env, 3)?;
        if a_set {
            let side = if a == 2.0 { 20.0 } else { 10.0 };
            env.call(2, &[ent(w), vec3([0.0, side, 0.0])])?;
        }
        done(env)
    }),
};

/// `spectator_observer_spawn` (`server/spectator.qc`): client `self` made
/// an observer at the intermission spot (else an observer spawn spot):
/// announced when it resets its frags and team or has none (and was not
/// already an observer, its `killcount` -666), its scores cleared on a
/// reset, every player state cleared, its body and guns removed, its
/// team set to -1 on a reset. Switched by `sv_rust_spectator`.
pub(super) const SPECTATOR_OBSERVER_SPAWN: Rule = Rule {
    function: "spectator_observer_spawn",
    cvar: "sv_rust_spectator",
    code: 0x3d0a435e2ba0da5e,
    parms: &[1],
    returns: 0,
    fields: &[
        "classname",
        "team",
        "killcount",
        "netname",
        "dmg_inflictor",
        "spectatortime",
        "enemy",
        "spectatorspeed",
        "iscreature",
        "health",
        "takedamage",
        "solid",
        "movetype",
        "flags",
        "armorvalue",
        "effects",
        "pauserotarmor_finished",
        "pauserothealth_finished",
        "pauseregen_finished",
        "damageforcescale",
        "death_time",
        "dead_frame",
        "alpha",
        "scale",
        "fade_time",
        "pain_frame",
        "pain_finished",
        "pushltime",
        "think",
        "nextthink",
        "clipgroup",
        "deadflag",
        "items",
        "weapons",
        "modelindex",
        "weapon",
        "weaponmodel",
        "weaponentity",
        "exteriorweaponentity",
        "velocity",
        "avelocity",
        "punchangle",
        "punchvector",
        "oldvelocity",
        "fire_endtime",
        "delay",
        "SendFlags",
        "customizeentityforclient",
        "touch",
    ],
    globals: &[
        "self",
        "time",
        "PL_VIEW_OFS",
        "PL_CROUCH_VIEW_OFS",
        "PL_MIN",
        "PL_MAX",
        "DAMAGE_NO",
        "DEAD_NO",
        "spectator_note",
    ],
    calls: &[
        "plugin_chain_observer_spawn",
        "player_clear",
        "find",
        "spawn_select",
        "error",
        "print_all",
        "score_clear",
        "spectator_camera_setup",
        "physics_set_view_offsets",
        "client_put_to_spot",
        "player_body_remove",
        "setmodel",
        "physics_set_sizes",
        "stdproc_nothing",
    ],
    strings: &["info_intermission", "No spawnpoints for observers?!?\n", "^4{1}^4 is spectating now", "", "observer", "null"],
    run: RuleRun::Acts(|env, args| {
        const CLASSNAME: usize = 0;
        const TEAM: usize = 1;
        const KILLCOUNT: usize = 2;
        const NETNAME: usize = 3;
        const SENDFLAGS: usize = 46;
        const CUSTOMIZE: usize = 47;
        const TOUCH: usize = 48;
        const G_SELF: usize = 0;
        /// `PRINT_INFO`, `SOLID_TRIGGER`, `MOVETYPE_QCWALK`,
        /// `FLAG_CLIENT | FLAG_NOTARGET`, and the `killcount` of an
        /// observer.
        const PRINT_INFO: f32 = 1.0;
        const SOLID_TRIGGER: f32 = 1.0;
        const MOVETYPE_QCWALK: f32 = 128.0;
        const OBSERVER_FLAGS: f32 = 136.0;
        const OBSERVER_KILLCOUNT: f32 = -666.0;
        let reset = args[0];
        env.call(0, &[])?;
        env.call(1, &[arg(0.0)])?;
        let ofs = env.field_ofs(CLASSNAME);
        let what = env.string(0);
        let mut spot = env.call(2, &[ent(0), [ofs, 0, 0], what])?[0];
        if spot == 0 {
            spot = env.call(3, &[arg(1.0)])?[0];
        }
        if spot == 0 {
            let text = env.string(1);
            env.call(4, &[text])?;
        }
        let me = env.global(G_SELF);
        if (Vm::truth(reset[0]) || env.field_float(me, TEAM)? <= 0.0) && env.field_float(me, KILLCOUNT)? != OBSERVER_KILLCOUNT {
            let name = [env.field(me, NETNAME)?, 0, 0];
            let (text, empty) = (env.string(2), env.string(3));
            env.call(5, &[arg(PRINT_INFO), text, name, empty, empty])?;
        }
        if Vm::truth(reset[0]) {
            let me = env.global(G_SELF);
            env.call(6, &[ent(me)])?;
        }
        let me = env.global(G_SELF);
        env.set_field(me, 4, 0)?;
        env.set_field(me, 5, env.global(1))?;
        env.set_field(me, CLASSNAME, env.string(4)[0])?;
        env.call(7, &[])?;
        let me = env.global(G_SELF);
        env.set_field(me, 6, 0)?;
        let (view, crouch) = (env.global_vec(2), env.global_vec(3));
        env.call(8, &[ent(me), vec3(view), vec3(crouch)])?;
        let me = env.global(G_SELF);
        // From `spectatorspeed` to `deadflag`, in the QuakeC's order.
        let damage_no = env.global(6);
        let dead_no = env.global(7);
        let nothing = env.function(13);
        let states: [(usize, u32); 24] = [
            (7, 1f32.to_bits()),
            (8, 0),
            (9, 1f32.to_bits()),
            (10, damage_no),
            (11, SOLID_TRIGGER.to_bits()),
            (12, MOVETYPE_QCWALK.to_bits()),
            (13, OBSERVER_FLAGS.to_bits()),
            (14, 0),
            (15, 0),
            (16, 0),
            (17, 0),
            (18, 0),
            (19, 0),
            (20, 0),
            (21, 0),
            (22, 0),
            (23, 0),
            (24, 0),
            (25, 0),
            (26, 0),
            (27, 0),
            (28, nothing),
            (29, 0),
            (30, 0),
        ];
        for (k, v) in states {
            env.set_field(me, k, v)?;
        }
        env.set_field(me, 31, dead_no)?;
        env.call(9, &[ent(spot)])?;
        let me = env.global(G_SELF);
        env.set_field(me, 32, 0)?;
        env.set_field(me, 33, 0)?;
        env.call(10, &[])?;
        let me = env.global(G_SELF);
        let null = env.string(5);
        env.call(11, &[ent(me), null])?;
        let me = env.global(G_SELF);
        let (min, max) = (vec3(env.global_vec(4)), vec3(env.global_vec(5)));
        env.call(12, &[ent(me), min, max, min, max])?;
        let me = env.global(G_SELF);
        env.set_field(me, 34, 0)?;
        env.set_field(me, 35, 0)?;
        env.set_field(me, 36, env.string(3)[0])?;
        env.set_field(me, 37, 0)?;
        env.set_field(me, 38, 0)?;
        env.set_field_float(me, KILLCOUNT, OBSERVER_KILLCOUNT)?;
        for k in 39..=42 {
            env.set_field_vec(me, k, [0.0; 3])?;
        }
        env.set_field_vec(me, 43, env.field_vec(me, 39)?)?;
        env.set_field_float(me, 44, -1.0)?;
        env.set_field(me, 45, 0)?;
        env.set_field_float(env.global(8), SENDFLAGS, 1.0)?;
        let me = env.global(G_SELF);
        env.set_field(me, CUSTOMIZE, 0)?;
        if Vm::truth(reset[0]) {
            env.set_field_float(me, TEAM, -1.0)?;
        }
        env.set_field(me, TOUCH, 0)?;
        Ok(Some([env.vm.globals[0]; 3]))
    }),
};

/// `player_obituary` (`server/player.qc`): the messages, scores, bot
/// chat and announcements of `targ`'s death by `attacker` (through
/// `inflictor`, of kind `deathtype`): a suicide (its own messages, the
/// weapon's suicide text, a frag lost but on a team change), a frag by a
/// player or named killer (a team kill, else the first blood, the
/// weapon's or the death kind's text, a frag scored but on a spawn
/// shield with `g_spawnfrags`, the kill sprees, the kill count sounds
/// and the double kill), or a death by the world (its text, a frag lost
/// by a player and the "botlike" sound at -5). Then where `targ` died,
/// its kill spree cleared and the client notification. Switched by
/// `sv_rust_obituary`.
pub(super) const PLAYER_OBITUARY: Rule = Rule {
    function: "player_obituary",
    cvar: "sv_rust_obituary",
    code: 0x471410b345c6e756,
    parms: &[1, 1, 1, 1],
    returns: 0,
    fields: &[
        "netname",
        "classname",
        "team",
        "killcount",
        "saboteur",
        "spawnshieldtime",
        "lastfrag",
        "taunt_soundtime",
        "message2",
        "message",
        "death_origin",
        "origin",
    ],
    globals: &[
        "self",
        "team_teams",
        "bot_talk",
        "bot_taunt",
        "weapon_deathtypestring",
        "weapon_deathtype",
        "weapon_fragprefix",
        "weapon_fragannounce",
        "player_obituary_firstblood",
        "sv_announcer_extra_firstblood",
        "g_spawnfrags",
        "time",
        "sv_announcer_extra_doublekill_interval",
        "sv_announcer_extra_doublekill",
        "sv_announcer_extra_pushfrag",
        "g_player_obituary",
        "sv_notification_type",
        "SP_SCORE",
    ],
    calls: &[
        "vm_strcat",
        "clienttype",
        "cvar_string",
        "bot_say",
        "team_colored_name",
        "player_obituary_print_center",
        "weapon_action",
        "vm_strstrofs",
        "vm_strreplace",
        "player_obituary_print_all",
        "score_give_frag",
        "vm_ftos",
        "notification",
        "random",
        "player_sound_voice_message",
        "plugin_team_ignored_for",
        "print_to",
        "announce",
        "stat_frag_add",
        "plugin_chain_player_obituary_frag",
        "score_player_add",
    ],
    strings: &[
        "^1",
        "player",
        "spectator",
        "bot_messages_suicide",
        "",
        "You are now on: {1}",
        "You have been moved into a different team to improve team balance\nYou are now on: {1}",
        "^1You grew too old without taking your medicine",
        "^1Don't shoot your team mates!",
        "^1You killed your own dumb self!",
        "couldn't resist the urge to self-destruct",
        "#",
        "{1}",
        "{",
        "{1} ",
        "{1} couldn't take it anymore",
        "{1} died",
        "{1} didn't become friends with the Lord of Teamplay",
        "{1} burned to death",
        "{1} couldn't resist the urge to self-destruct",
        "{1} ended it all after a {2} kill spree",
        "bot_messages_teamkill",
        "^7: ",
        "bot_messages_frag",
        "taunt",
        "bot_messages_teamkilled",
        "bot_messages_fragged",
        "bot_messages_fragged_priv",
        "^1Moron! You fragged {1}, a team mate!",
        "{1} mows down a team mate",
        "{1}'s {2} kill spree was ended by a team mate!",
        "{1} ended a {2} kill spree by killing a team mate",
        "{1} drew first blood",
        "^1First blood",
        "^1First victim",
        "^5First ^1Blood",
        "{1} was blasted by {2}",
        "{2}",
        " {2}",
        "{1} was drowned by {2}",
        "{1} was slimed by {2}",
        "{1} was cooked by {2}",
        "{1} was grounded by {2}",
        "{1} was burnt to death by {2}",
        "{1} was {3}^1fragged by {2}",
        "^3SPAWN",
        "{1}'s {3} kill spree was ended by {2}",
        "{1} has {2} frags in a row",
        "sv_player_killcount_",
        "_announce_sound",
        "_announce_message",
        "^3Excellent",
        "^4You {2}^4fragged ^7{1}",
        "^1You were {2}^1fragged by ^7{1}",
        "^1Watch your step!",
        "{1} drowned",
        "{1} was slimed",
        "{1} turned into hot slag",
        "{1} hit the ground with a crunch",
        "{1} burnt to death",
        "announcer/male/botlike.wav",
        "{1} died with a {2} kill spree",
    ],
    run: RuleRun::Acts(|env, args| obituary(env, args)),
};

/// The body of [`PLAYER_OBITUARY`], in the QuakeC's call order (the
/// temporary strings and the random numbers drawn depend on it).
fn obituary(env: &mut RuleEnv, args: &[[u32; 3]]) -> anyhow::Result<Option<[u32; 3]>> {
    const NETNAME: usize = 0;
    const CLASSNAME: usize = 1;
    const TEAM: usize = 2;
    const KILLCOUNT: usize = 3;
    const SABOTEUR: usize = 4;
    const SPAWNSHIELDTIME: usize = 5;
    const LASTFRAG: usize = 6;
    const TAUNT_SOUNDTIME: usize = 7;
    const MESSAGE2: usize = 8;
    const MESSAGE: usize = 9;
    const DEATH_ORIGIN: usize = 10;
    const ORIGIN: usize = 11;
    const G_SELF: usize = 0;
    const G_TEAM_TEAMS: usize = 1;
    const G_BOT_TALK: usize = 2;
    const G_BOT_TAUNT: usize = 3;
    const G_DEATHTYPESTRING: usize = 4;
    const G_DEATHTYPE: usize = 5;
    const G_FRAGPREFIX: usize = 6;
    const G_FRAGANNOUNCE: usize = 7;
    const G_FIRSTBLOOD: usize = 8;
    const G_FIRSTBLOOD_SOUND: usize = 9;
    const G_SPAWNFRAGS: usize = 10;
    const G_TIME: usize = 11;
    const G_DOUBLEKILL_INTERVAL: usize = 12;
    const G_DOUBLEKILL: usize = 13;
    const G_PUSHFRAG: usize = 14;
    const G_OBITUARY: usize = 15;
    const G_NOTIFICATION: usize = 16;
    const G_SP_SCORE: usize = 17;
    const F_STRCAT: usize = 0;
    const F_CLIENTTYPE: usize = 1;
    const F_CVAR_STRING: usize = 2;
    const F_BOT_SAY: usize = 3;
    const F_TEAM_NAME: usize = 4;
    const F_CENTER: usize = 5;
    const F_WEAPON_ACTION: usize = 6;
    const F_STRSTROFS: usize = 7;
    const F_STRREPLACE: usize = 8;
    const F_ALL: usize = 9;
    const F_GIVE_FRAG: usize = 10;
    const F_FTOS: usize = 11;
    const F_NOTIFICATION: usize = 12;
    const F_RANDOM: usize = 13;
    const F_VOICE: usize = 14;
    const F_TEAM_IGNORED: usize = 15;
    const F_PRINT_TO: usize = 16;
    const F_ANNOUNCE: usize = 17;
    const F_STAT_FRAG: usize = 18;
    const F_PLUGIN_FRAG: usize = 19;
    const F_SCORE_ADD: usize = 20;
    const S_RED: usize = 0;
    const S_EMPTY: usize = 4;
    /// `VM_CLIENTTYPE_BOT`, `PRINT_CENTER`, `NOTIFICATION_DEATH`,
    /// `WEAPON_REQUEST_SUICIDEMESSAGE`, `WEAPON_REQUEST_KILLMESSAGE`.
    const CLIENTTYPE_BOT: f32 = 2.0;
    const PRINT_CENTER: f32 = 0.0;
    const NOTIFICATION_DEATH: f32 = 0.0;
    const REQUEST_SUICIDEMESSAGE: f32 = 5.0;
    const REQUEST_KILLMESSAGE: f32 = 6.0;
    /// The `DEATH_*` kinds.
    const DEATH_SPECIAL_START: f32 = 10000.0;
    const DEATH_FALL: f32 = 10000.0;
    const DEATH_DROWN: f32 = 10002.0;
    const DEATH_HURTTRIGGER: f32 = 10003.0;
    const DEATH_LAVA: f32 = 10004.0;
    const DEATH_SLIME: f32 = 10005.0;
    const DEATH_KILL: f32 = 10006.0;
    const DEATH_TEAMCHANGE: f32 = 10009.0;
    const DEATH_AUTOTEAMCHANGE: f32 = 10010.0;
    const DEATH_ROT: f32 = 10013.0;
    const DEATH_MIRRORDAMAGE: f32 = 10014.0;
    const DEATH_FIRE: f32 = 10017.0;
    /// `WEP_FIRST`, `WEP_LAST`: the weapons `DEATH_WEAPONOF` may name.
    const WEP_FIRST: f32 = 1.0;
    const WEP_LAST: f32 = 39.0;
    let (attacker, inflictor, targ) = (args[0][0], args[1][0], args[2][0]);
    let deathtype = f32::from_bits(args[3][0]);
    let st = |env: &RuleEnv, k: usize| env.string(k);
    let empty = st(env, S_EMPTY);
    let all = |env: &mut RuleEnv, s: [u32; 3], a1: [u32; 3], a2: [u32; 3], a3: [u32; 3]| -> anyhow::Result<()> {
        env.call(F_ALL, &[s, a1, a2, a3])?;
        Ok(())
    };
    let center = |env: &mut RuleEnv, to: u32, s: [u32; 3], a1: [u32; 3], a2: [u32; 3]| -> anyhow::Result<()> {
        let empty = env.string(S_EMPTY);
        env.call(F_CENTER, &[ent(to), s, a1, a2, empty])?;
        Ok(())
    };
    let is_bot = |env: &mut RuleEnv, e: u32| -> anyhow::Result<bool> {
        Ok(f32::from_bits(env.call(F_CLIENTTYPE, &[ent(e)])?[0]) == CLIENTTYPE_BOT)
    };
    let random = |env: &mut RuleEnv| -> anyhow::Result<f32> { Ok(f32::from_bits(env.call(F_RANDOM, &[])?[0])) };
    let has = |env: &mut RuleEnv, s: [u32; 3], k: usize| -> anyhow::Result<bool> {
        let needle = env.string(k);
        Ok(f32::from_bits(env.call(F_STRSTROFS, &[s, needle, arg(0.0)])?[0]) >= 0.0)
    };
    let gstr = |env: &RuleEnv, k: usize| [env.global(k), 0, 0];
    let weapon_of = |d: f32| if d >= DEATH_SPECIAL_START { 0.0 } else { bitand(d, 255) };
    let valid = |w: f32| w >= WEP_FIRST && w <= WEP_LAST;
    let killcount = |env: &RuleEnv, e: u32| env.field_float(e, KILLCOUNT);

    let s = [env.field(targ, NETNAME)?, 0, 0];
    let red = st(env, S_RED);
    let s_red = env.call(F_STRCAT, &[red, s, red])?;
    let a = [env.field(attacker, NETNAME)?, 0, 0];
    let a_red = env.call(F_STRCAT, &[red, a, red])?;
    let attacker_is_player = env.field_is(attacker, CLASSNAME, b"player")?
        || (env.global_true(G_TEAM_TEAMS) && env.field_is(attacker, CLASSNAME, b"spectator")? && env.field_float(attacker, TEAM)? > 0.0);
    if targ == attacker {
        if is_bot(env, attacker)? {
            let k = st(env, 3);
            let m = env.call(F_CVAR_STRING, &[k])?;
            env.call(F_BOT_SAY, &[ent(attacker), arg(0.0), ent(0), m, empty])?;
        }
        if deathtype == DEATH_TEAMCHANGE || deathtype == DEATH_AUTOTEAMCHANGE {
            let team = env.field(targ, TEAM)?;
            let name = env.call(F_TEAM_NAME, &[[team, 0, 0]])?;
            let k = if deathtype == DEATH_TEAMCHANGE { 5 } else { 6 };
            center(env, targ, st(env, k), name, empty)?;
        } else {
            let k = match deathtype {
                DEATH_ROT => 7,
                DEATH_MIRRORDAMAGE => 8,
                _ => 9,
            };
            center(env, targ, st(env, k), empty, empty)?;
        }
        let w = weapon_of(deathtype);
        if valid(w) {
            env.set_global(G_DEATHTYPESTRING, st(env, 10)[0]);
            env.set_global_float(G_DEATHTYPE, deathtype);
            env.call(F_WEAPON_ACTION, &[arg(w), arg(REQUEST_SUICIDEMESSAGE)])?;
            let d = gstr(env, G_DEATHTYPESTRING);
            if has(env, d, 11)? {
                let (hash, one) = (st(env, 11), st(env, 12));
                let d = gstr(env, G_DEATHTYPESTRING);
                let m = env.call(F_STRREPLACE, &[hash, one, d])?;
                all(env, m, s_red, empty, empty)?;
            } else if has(env, gstr(env, G_DEATHTYPESTRING), 13)? {
                all(env, gstr(env, G_DEATHTYPESTRING), s_red, empty, empty)?;
            } else {
                let m = env.call(F_STRCAT, &[st(env, 14), gstr(env, G_DEATHTYPESTRING)])?;
                all(env, m, s_red, empty, empty)?;
            }
        } else {
            let k = match deathtype {
                DEATH_KILL => Some(15),
                DEATH_ROT => Some(16),
                DEATH_MIRRORDAMAGE => Some(17),
                DEATH_FIRE => Some(18),
                DEATH_TEAMCHANGE => None,
                _ => Some(19),
            };
            if let Some(k) = k {
                all(env, st(env, k), s_red, empty, empty)?;
            }
        }
        if deathtype != DEATH_TEAMCHANGE {
            env.call(F_GIVE_FRAG, &[ent(attacker), ent(targ), arg(-1.0)])?;
        }
        if killcount(env, targ)? > 2.0 {
            let n = env.call(F_FTOS, &[arg(killcount(env, targ)?)])?;
            all(env, st(env, 20), s_red, n, empty)?;
        }
    } else if attacker_is_player || !env.vm.string(a[0] as i32).is_empty() {
        let same_team = |env: &RuleEnv| -> anyhow::Result<bool> {
            Ok(env.global_true(G_TEAM_TEAMS) && env.field_float(attacker, TEAM)? == env.field_float(targ, TEAM)?)
        };
        // `name^7: `, after the chat line's cvar.
        let say = |env: &mut RuleEnv, who: u32, cvar: usize, named: Option<u32>| -> anyhow::Result<()> {
            let k = env.string(cvar);
            let m = env.call(F_CVAR_STRING, &[k])?;
            let tail = match named {
                Some(e) => {
                    let name = [env.field(e, NETNAME)?, 0, 0];
                    let colon = env.string(22);
                    env.call(F_STRCAT, &[name, colon])?
                }
                None => env.string(S_EMPTY),
            };
            env.call(F_BOT_SAY, &[ent(who), arg(0.0), ent(0), m, tail])?;
            Ok(())
        };
        if is_bot(env, attacker)? {
            if env.global_true(G_BOT_TALK) && random(env)? < env.global_float(G_BOT_TALK) {
                let cvar = if same_team(env)? { 21 } else { 23 };
                say(env, attacker, cvar, Some(targ))?;
            }
            if env.global_true(G_BOT_TAUNT) && random(env)? <= env.global_float(G_BOT_TAUNT) {
                let old = env.global(G_SELF);
                env.set_global(G_SELF, attacker);
                let taunt = st(env, 24);
                env.call(F_VOICE, &[taunt, empty])?;
                env.set_global(G_SELF, old);
            }
        }
        if is_bot(env, targ)? && env.global_true(G_BOT_TALK) && attacker_is_player && random(env)? <= env.global_float(G_BOT_TALK) {
            if same_team(env)? {
                say(env, targ, 25, Some(attacker))?;
            } else if random(env)? < 0.5 {
                say(env, targ, 26, None)?;
            } else {
                say(env, targ, 27, Some(attacker))?;
            }
        }
        let team_kill = same_team(env)?
            && !env.field_true(targ, SABOTEUR)?
            && attacker_is_player
            && !Vm::truth(env.call(F_TEAM_IGNORED, &[ent(targ)])?[0]);
        if team_kill {
            env.call(F_PRINT_TO, &[ent(attacker), arg(PRINT_CENTER), st(env, 28), s, empty, empty])?;
            all(env, st(env, 29), a_red, empty, empty)?;
            if killcount(env, targ)? > 2.0 {
                let n = env.call(F_FTOS, &[arg(killcount(env, targ)?)])?;
                all(env, st(env, 30), s_red, n, empty)?;
            }
            if killcount(env, attacker)? > 2.0 {
                let n = env.call(F_FTOS, &[arg(killcount(env, attacker)?)])?;
                all(env, st(env, 31), a_red, n, empty)?;
            }
            env.set_field_float(attacker, KILLCOUNT, 0.0)?;
        } else {
            env.set_global(G_FRAGPREFIX, empty[0]);
            if !env.global_true(G_FIRSTBLOOD) {
                env.set_global_float(G_FIRSTBLOOD, 1.0);
                all(env, st(env, 32), a_red, empty, empty)?;
                center(env, attacker, st(env, 33), empty, empty)?;
                center(env, targ, st(env, 34), empty, empty)?;
                if !env.vm.string(env.global(G_FIRSTBLOOD_SOUND) as i32).is_empty() {
                    env.call(F_ANNOUNCE, &[ent(attacker), gstr(env, G_FIRSTBLOOD_SOUND), st(env, 35)])?;
                }
            }
            let pushfrag = |env: &mut RuleEnv| -> anyhow::Result<()> {
                if !env.vm.string(env.global(G_PUSHFRAG) as i32).is_empty() {
                    let empty = env.string(S_EMPTY);
                    env.call(F_ANNOUNCE, &[ent(targ), gstr(env, G_PUSHFRAG), empty])?;
                    env.call(F_ANNOUNCE, &[ent(attacker), gstr(env, G_PUSHFRAG), empty])?;
                }
                Ok(())
            };
            let w = weapon_of(deathtype);
            if valid(w) {
                env.set_global(G_DEATHTYPESTRING, st(env, 36)[0]);
                env.set_global_float(G_DEATHTYPE, deathtype);
                env.set_global(G_FRAGANNOUNCE, empty[0]);
                env.call(F_WEAPON_ACTION, &[arg(w), arg(REQUEST_KILLMESSAGE)])?;
                if has(env, gstr(env, G_DEATHTYPESTRING), 11)? {
                    let (hash, two) = (st(env, 11), st(env, 37));
                    let r = env.call(F_STRREPLACE, &[hash, two, gstr(env, G_DEATHTYPESTRING)])?;
                    let m = env.call(F_STRCAT, &[st(env, 14), r])?;
                    all(env, m, s_red, a_red, empty)?;
                } else if has(env, gstr(env, G_DEATHTYPESTRING), 13)? {
                    let m = env.call(F_STRCAT, &[red, gstr(env, G_DEATHTYPESTRING)])?;
                    all(env, m, s_red, a_red, empty)?;
                } else {
                    let m = env.call(F_STRCAT, &[st(env, 14), gstr(env, G_DEATHTYPESTRING), st(env, 38)])?;
                    all(env, m, s_red, a_red, empty)?;
                }
            } else if deathtype == DEATH_DROWN {
                all(env, st(env, 39), s_red, a_red, empty)?;
            } else if deathtype == DEATH_SLIME {
                all(env, st(env, 40), s_red, a_red, empty)?;
            } else if deathtype == DEATH_LAVA {
                all(env, st(env, 41), s_red, a_red, empty)?;
            } else if deathtype == DEATH_FALL {
                all(env, st(env, 42), s_red, a_red, empty)?;
                pushfrag(env)?;
            } else if deathtype == DEATH_HURTTRIGGER {
                pushfrag(env)?;
                if !env.vm.string(env.field(inflictor, MESSAGE2)? as i32).is_empty() {
                    let m2 = [env.field(inflictor, MESSAGE2)?, 0, 0];
                    let p = f32::from_bits(env.call(F_STRSTROFS, &[m2, st(env, 11), arg(0.0)])?[0]);
                    let m2 = [env.field(inflictor, MESSAGE2)?, 0, 0];
                    let m = if p < 0.0 {
                        env.call(F_STRCAT, &[st(env, 14), m2, st(env, 38)])?
                    } else {
                        let r = env.call(F_STRREPLACE, &[st(env, 11), st(env, 37), m2])?;
                        env.call(F_STRCAT, &[st(env, 14), r])?
                    };
                    all(env, m, s_red, a_red, empty)?;
                }
            } else if deathtype == DEATH_FIRE {
                all(env, st(env, 43), s_red, a_red, empty)?;
            } else if !Vm::truth(env.call(F_PLUGIN_FRAG, &[arg(deathtype), ent(targ), ent(inflictor), ent(attacker)])?[0]) {
                all(env, st(env, 44), s_red, a_red, gstr(env, G_FRAGPREFIX))?;
            }
            if attacker_is_player {
                let time = env.global_float(G_TIME);
                let shielded = env.global_true(G_SPAWNFRAGS)
                    && (env.field_float(targ, SPAWNSHIELDTIME)? > time || env.field_float(attacker, SPAWNSHIELDTIME)? > time);
                if shielded {
                    let p = env.call(F_STRCAT, &[st(env, 45), gstr(env, G_FRAGPREFIX)])?;
                    env.set_global(G_FRAGPREFIX, p[0]);
                } else {
                    env.call(F_STAT_FRAG, &[ent(attacker), ent(targ), arg(deathtype)])?;
                    env.call(F_GIVE_FRAG, &[ent(attacker), ent(targ), arg(1.0)])?;
                }
                if killcount(env, targ)? > 2.0 {
                    let n = env.call(F_FTOS, &[arg(killcount(env, targ)?)])?;
                    all(env, st(env, 46), s_red, a_red, n)?;
                }
                let k = killcount(env, attacker)? + 1.0;
                env.set_field_float(attacker, KILLCOUNT, k)?;
                if killcount(env, attacker)? > 2.0 {
                    let n = env.call(F_FTOS, &[arg(killcount(env, attacker)?)])?;
                    all(env, st(env, 47), a_red, n, empty)?;
                }
                let mut fragtime = env.global_float(G_TIME);
                let killcount_cvar = |env: &mut RuleEnv, tail: usize| -> anyhow::Result<[u32; 3]> {
                    let n = env.call(F_FTOS, &[arg(env.field_float(attacker, KILLCOUNT)?)])?;
                    let (head, tail) = (env.string(48), env.string(tail));
                    let name = env.call(F_STRCAT, &[head, n, tail])?;
                    env.call(F_CVAR_STRING, &[name])
                };
                let sound = killcount_cvar(env, 49)?;
                if !env.vm.string(sound[0] as i32).is_empty() {
                    let message = killcount_cvar(env, 50)?;
                    env.call(F_ANNOUNCE, &[ent(attacker), sound, message])?;
                } else {
                    let time = env.global_float(G_TIME);
                    let recent = time - env.field_float(attacker, LASTFRAG)? < env.global_float(G_DOUBLEKILL_INTERVAL)
                        && env.field_float(attacker, LASTFRAG)? != 0.0
                        && !env.vm.string(env.global(G_DOUBLEKILL) as i32).is_empty();
                    if recent {
                        env.call(F_ANNOUNCE, &[ent(attacker), gstr(env, G_DOUBLEKILL), st(env, 51)])?;
                        fragtime = 0.0;
                    }
                }
                env.set_field_float(attacker, TAUNT_SOUNDTIME, env.global_float(G_TIME) + 1.0)?;
                env.set_field_float(attacker, LASTFRAG, fragtime)?;
                if !env.vm.string(env.global(G_FRAGANNOUNCE) as i32).is_empty() {
                    env.call(F_ANNOUNCE, &[ent(targ), gstr(env, G_FRAGANNOUNCE), empty])?;
                    env.call(F_ANNOUNCE, &[ent(attacker), gstr(env, G_FRAGANNOUNCE), empty])?;
                    env.set_global(G_FRAGANNOUNCE, empty[0]);
                }
                center(env, attacker, st(env, 52), s, gstr(env, G_FRAGPREFIX))?;
            }
            center(env, targ, st(env, 53), a, gstr(env, G_FRAGPREFIX))?;
            env.set_global(G_FRAGPREFIX, empty[0]);
        }
    } else {
        if is_bot(env, targ)? && env.global_true(G_BOT_TALK) && random(env)? <= env.global_float(G_BOT_TALK) {
            let k = st(env, 3);
            let m = env.call(F_CVAR_STRING, &[k])?;
            env.call(F_BOT_SAY, &[ent(targ), arg(0.0), ent(0), m, empty])?;
        }
        center(env, targ, st(env, 54), empty, empty)?;
        if deathtype == DEATH_HURTTRIGGER && !env.vm.string(env.field(inflictor, MESSAGE)? as i32).is_empty() {
            let m = [env.field(inflictor, MESSAGE)?, 0, 0];
            let line = env.call(F_STRCAT, &[st(env, 14), m])?;
            all(env, line, s_red, empty, empty)?;
        } else {
            let k = match deathtype {
                DEATH_DROWN => 55,
                DEATH_SLIME => 56,
                DEATH_LAVA => 57,
                DEATH_FALL => 58,
                DEATH_FIRE => 59,
                _ => 16,
            };
            all(env, st(env, k), s_red, empty, empty)?;
        }
        if env.field_is(targ, CLASSNAME, b"player")? {
            env.call(F_GIVE_FRAG, &[ent(targ), ent(targ), arg(-1.0)])?;
            let field = env.global(G_SP_SCORE);
            if f32::from_bits(env.call(F_SCORE_ADD, &[ent(targ), [field, 0, 0], arg(0.0)])?[0]) == -5.0 {
                env.call(F_ANNOUNCE, &[ent(targ), st(env, 60), empty])?;
            }
        }
        if killcount(env, targ)? > 2.0 {
            let n = env.call(F_FTOS, &[arg(killcount(env, targ)?)])?;
            all(env, st(env, 61), s_red, n, empty)?;
        }
    }
    env.set_field_vec(targ, DEATH_ORIGIN, env.field_vec(targ, ORIGIN)?)?;
    if env.field_true(targ, KILLCOUNT)? {
        env.set_field_float(targ, KILLCOUNT, 0.0)?;
    }
    if env.global_true(G_OBITUARY) && env.global_true(G_NOTIFICATION) {
        env.call(F_NOTIFICATION, &[ent(attacker), arg(NOTIFICATION_DEATH), arg(deathtype), ent(targ)])?;
    }
    Ok(Some([env.vm.globals[0]; 3]))
}

/// `client_team_change` (`server/client.qc`): client `self` asking for
/// team `destteam` (-1: the smallest, only taken when smaller than its
/// own; a player without a team may only join when allowed); nothing
/// when it already is on that team without a pending kill, else the
/// change through `client_team_change_kill`. Switched by
/// `sv_rust_teams`.
pub(super) const CLIENT_TEAM_CHANGE: Rule = Rule {
    function: "client_team_change",
    cvar: "sv_rust_teams",
    code: 0xf2543e3fa1e2eaf2,
    parms: &[1],
    returns: 0,
    fields: &["team", "classname", "killindicator"],
    globals: &["self", "team1", "team2", "team3", "team4"],
    calls: &["client_join_allowed", "team_teams_allowed", "team_find_smallest", "client_team_change_kill"],
    strings: &[],
    run: RuleRun::Acts(|env, a| {
        const TEAM: usize = 0;
        const CLASSNAME: usize = 1;
        const KILLINDICATOR: usize = 2;
        const G_SELF: usize = 0;
        const G_TEAM1: usize = 1;
        /// `COLOR_TEAM1` to `COLOR_TEAM4`; 999 counts a player without
        /// a team as on a team bigger than any.
        const COLORS: [f32; 4] = [5.0, 14.0, 13.0, 10.0];
        const NO_TEAM_COUNT: f32 = 999.0;
        let done = |env: &RuleEnv| Ok(Some([env.vm.globals[0]; 3]));
        let mut destteam = f32::from_bits(a[0][0]);
        let me = env.global(G_SELF);
        if env.field_float(me, TEAM)? <= 0.0 && destteam > 0.0 && !Vm::truth(env.call(0, &[])?[0]) {
            return done(env);
        }
        let me = env.global(G_SELF);
        if env.field_is(me, CLASSNAME, b"player")? && destteam == -1.0 {
            env.call(1, &[ent(me)])?;
            let me = env.global(G_SELF);
            let t = f32::from_bits(env.call(2, &[ent(me)])?[0]);
            let team = env.field_float(env.global(G_SELF), TEAM)?;
            let c0 = match COLORS.iter().position(|&c| c == team) {
                Some(i) => env.global_float(G_TEAM1 + i),
                None => NO_TEAM_COUNT,
            };
            if let Some(i) = [1.0, 2.0, 3.0, 4.0].iter().position(|&n| n == t) {
                if c0 > env.global_float(G_TEAM1 + i) {
                    destteam = COLORS[i];
                }
            }
            if destteam == -1.0 {
                return done(env);
            }
        }
        let me = env.global(G_SELF);
        if destteam == env.field_float(me, TEAM)? && destteam >= 0.0 && env.field(me, KILLINDICATOR)? == 0 {
            return done(env);
        }
        env.call(3, &[arg(destteam)])?;
        done(env)
    }),
};

/// `player_body_animation_copy` (`server/player/body.qc`): player
/// `from`'s akimbo animation shift and left hand, body scale and place
/// (and its gun model's, when both bodies have one) and every animation
/// (`anim_*`) given to player `to`. Switched by `sv_rust_body`.
pub(super) const PLAYER_BODY_ANIMATION_COPY: Rule = Rule {
    function: "player_body_animation_copy",
    cvar: "sv_rust_body",
    code: 0xbdc5ed21ef459d39,
    parms: &[1, 1],
    returns: 0,
    fields: &[
        "akimbo_animation_shift",
        "akimbo_use_left_hand",
        "body",
        "scale",
        "origin",
        "exteriorweaponentity",
        "anim_die1",
        "anim_die2",
        "anim_draw",
        "anim_duck",
        "anim_duckwalk",
        "anim_duckjump",
        "anim_duckidle",
        "anim_idle",
        "anim_jump",
        "anim_pain1",
        "anim_pain2",
        "anim_shoot",
        "anim_taunt",
        "anim_run",
        "anim_runbackwards",
        "anim_strafeleft",
        "anim_straferight",
        "anim_forwardright",
        "anim_forwardleft",
        "anim_backright",
        "anim_backleft",
        "anim_melee",
        "anim_melee2",
        "anim_dead1",
        "anim_dead2",
        "anim_stand",
    ],
    globals: &[],
    calls: &["setorigin"],
    strings: &[],
    run: RuleRun::Acts(|env, a| {
        const SHIFT: usize = 0;
        const LEFT_HAND: usize = 1;
        const BODY: usize = 2;
        const SCALE: usize = 3;
        const ORIGIN: usize = 4;
        const EXTERIOR: usize = 5;
        /// The `anim_*` vectors, in the QuakeC's order.
        const ANIMS: std::ops::Range<usize> = 6..32;
        let (to, from) = (a[0][0], a[1][0]);
        env.set_field(to, SHIFT, env.field(from, SHIFT)?)?;
        env.set_field_vec(to, LEFT_HAND, env.field_vec(from, LEFT_HAND)?)?;
        let body = env.field(to, BODY)?;
        env.set_field(body, SCALE, env.field(env.field(from, BODY)?, SCALE)?)?;
        let body = env.field(to, BODY)?;
        let at = env.field_vector(env.field(from, BODY)?, ORIGIN)?;
        env.call(0, &[ent(body), at])?;
        let from_gun = env.field(env.field(from, BODY)?, EXTERIOR)?;
        if from_gun != 0 && env.field(env.field(to, BODY)?, EXTERIOR)? != 0 {
            let gun = env.field(env.field(to, BODY)?, EXTERIOR)?;
            let at = env.field_vector(env.field(env.field(from, BODY)?, EXTERIOR)?, ORIGIN)?;
            env.call(0, &[ent(gun), at])?;
        }
        for k in ANIMS {
            env.set_field_vec(to, k, env.field_vec(from, k)?)?;
        }
        Ok(Some([env.vm.globals[0]; 3]))
    }),
};

/// `item_start` (`server/item.qc`): item `self` set up, a dropped one
/// (`dropped*`: removed with `g_pickup_nodrop` or in a no-drop brush,
/// else tossed and fading after `g_pickup_dropped_lifetime`) or a map
/// one (removed without `g_pickup_items`, when a plugin forbids it, or
/// when meant only for teams or only for free for all; else aligned or
/// dropped to the floor, its sounds precached, marked for the bots'
/// item search); then its bot value, models (`defitemmodel` for its
/// far level of detail), sounds, respawn time (the map's `wait` with
/// `g_pickup_use_wait`), name, kind and flags, its size, a team's
/// random pick or a powerup's first respawn scheduled. Sets
/// `item_start_failed`. Switched by `sv_rust_items`.
pub(super) const ITEM_START: Rule = Rule {
    function: "item_start",
    cvar: "sv_rust_items",
    code: 0xec7c716c6c295ba1,
    parms: &[1, 1, 1, 1, 1, 1, 1, 1, 1, 1],
    returns: 0,
    fields: &[
        "classname",
        "reset",
        "movetype",
        "origin",
        "bot_pickup",
        "bot_pickupevalfunc",
        "bot_pickupbasevalue",
        "culltracemode",
        "mdl",
        "noise",
        "wait",
        "respawntime",
        "respawntimejitter",
        "netname",
        "items",
        "flags",
        "targetname",
        "noalign",
        "touch",
        "modelindex_lod1",
        "modelindex",
        "modelindex_lod0",
        "customizeentityforclient",
        "effects",
        "health",
        "armorvalue",
        "modelflags",
        "colormap",
        "state",
        "team",
        "cnt",
        "notteam",
        "notfree",
        "spawnflags",
        "weapons",
        "weapons_extra",
        "message2",
    ],
    globals: &[
        "self",
        "item_start_failed",
        "g_pickup_nodrop",
        "g_pickup_dropped_lifetime",
        "time",
        "trace_dpstartcontents",
        "sv_gameplayfix_item_ignore_nodrop",
        "sv_item_tracecull",
        "g_pickup_use_wait",
        "item_team_linker",
        "entity_per_player_entities",
        "g_pickup_items",
        "team_teams",
        "weapon_spawned_list",
        "weapon_spawned_extra_list",
    ],
    calls: &[
        "vm_substring",
        "remove",
        "stdproc_remove",
        "entity_fade_setup",
        "vm_traceline",
        "item_customize",
        "setmodel",
        "setsize",
        "item_show",
        "spawn",
        "item_find_team",
        "entity_initialize",
        "item_schedule_initial_respawn",
        "item_touch",
        "print",
        "plugin_chain_ItemForbidden",
        "setorigin",
        "item_drop_to_floor",
        "item_reset",
        "item_precache",
        "precache_sound",
    ],
    strings: &[
        "",
        "dropped",
        "removed non-teamplay ",
        "removed non-FFA ",
        "\n",
        "misc/itemrespawn.wav",
        "misc/itemrespawncountdown.wav",
        "misc/strength_respawn.wav",
        "misc/shield_respawn.wav",
        "###item###",
    ],
    run: RuleRun::Acts(item_start),
};

/// The body of [`ITEM_START`]; `self` is read once, as nothing it calls
/// changes it.
fn item_start(env: &mut RuleEnv, a: &[[u32; 3]]) -> anyhow::Result<Option<[u32; 3]>> {
    const CLASSNAME: usize = 0;
    const RESET: usize = 1;
    const MOVETYPE: usize = 2;
    const ORIGIN: usize = 3;
    const BOT_PICKUP: usize = 4;
    const BOT_EVALFUNC: usize = 5;
    const BOT_BASEVALUE: usize = 6;
    const CULLTRACEMODE: usize = 7;
    const MDL: usize = 8;
    const NOISE: usize = 9;
    const WAIT: usize = 10;
    const RESPAWNTIME: usize = 11;
    const RESPAWNTIMEJITTER: usize = 12;
    const NETNAME: usize = 13;
    const ITEMS: usize = 14;
    const FLAGS: usize = 15;
    const TARGETNAME: usize = 16;
    const NOALIGN: usize = 17;
    const TOUCH: usize = 18;
    const LOD1: usize = 19;
    const MODELINDEX: usize = 20;
    const LOD0: usize = 21;
    const CUSTOMIZE: usize = 22;
    const EFFECTS: usize = 23;
    const HEALTH: usize = 24;
    const ARMORVALUE: usize = 25;
    const MODELFLAGS: usize = 26;
    const COLORMAP: usize = 27;
    const STATE: usize = 28;
    const TEAM: usize = 29;
    const CNT: usize = 30;
    const NOTTEAM: usize = 31;
    const NOTFREE: usize = 32;
    const SPAWNFLAGS: usize = 33;
    const WEAPONS: usize = 34;
    const WEAPONS_EXTRA: usize = 35;
    const MESSAGE2: usize = 36;
    const G_SELF: usize = 0;
    const G_FAILED: usize = 1;
    const G_NODROP: usize = 2;
    const G_LIFETIME: usize = 3;
    const G_TIME: usize = 4;
    const G_STARTCONTENTS: usize = 5;
    const G_IGNORE_NODROP: usize = 6;
    const G_TRACECULL: usize = 7;
    const G_USE_WAIT: usize = 8;
    const G_LINKER: usize = 9;
    const G_PER_PLAYER: usize = 10;
    const G_PICKUP_ITEMS: usize = 11;
    const G_TEAMS: usize = 12;
    const G_SPAWNED: usize = 13;
    const G_SPAWNED_EXTRA: usize = 14;
    const F_SUBSTRING: usize = 0;
    const F_REMOVE: usize = 1;
    const F_STDPROC_REMOVE: usize = 2;
    const F_FADE: usize = 3;
    const F_TRACELINE: usize = 4;
    const F_CUSTOMIZE: usize = 5;
    const F_SETMODEL: usize = 6;
    const F_SETSIZE: usize = 7;
    const F_SHOW: usize = 8;
    const F_SPAWN: usize = 9;
    const F_FIND_TEAM: usize = 10;
    const F_INITIALIZE: usize = 11;
    const F_INITIAL_RESPAWN: usize = 12;
    const F_TOUCH: usize = 13;
    const F_PRINT: usize = 14;
    const F_FORBIDDEN: usize = 15;
    const F_SETORIGIN: usize = 16;
    const F_DROP_TO_FLOOR: usize = 17;
    const F_ITEM_RESET: usize = 18;
    const F_PRECACHE: usize = 19;
    const F_PRECACHE_SOUND: usize = 20;
    const S_EMPTY: usize = 0;
    /// `MOVETYPE_NONE`, `MOVETYPE_TOSS`, `TRACE_MOVE_NORMAL`,
    /// `DPCONTENTS_NODROP`, `CULLTRACEMODE_NONE`, `FLAG_ITEM`,
    /// `FLAG_POWERUP`, `FLAG_WEAPON`, `EF_LOWPRECISION`, `EF_NODRAW`,
    /// `MF_ROTATE`, a grey colormap, `ITEM_STRENGTH`,
    /// `ITEM_INVINCIBLE`, `ITEM_POWERUPS | ITEM_HEALTH | ITEM_ARMOR |
    /// ITEM_KEYS`, `INITPRIO_FINDTARGET`, `INITPRIO_DROPTOFLOOR`.
    const MOVETYPE_NONE: f32 = 0.0;
    const MOVETYPE_TOSS: f32 = 6.0;
    const TRACE_MOVE_NORMAL: f32 = 0.0;
    const DPCONTENTS_NODROP: i32 = 128;
    const CULLTRACEMODE_NONE: f32 = 4.0;
    const FLAG_ITEM: f32 = 256.0;
    const FLAG_POWERUP: i32 = 16384;
    const FLAG_WEAPON: i32 = 8192;
    const EF_LOWPRECISION: i32 = 4194304;
    const EF_NODRAW: i32 = 16;
    const MF_ROTATE: i32 = 8;
    const GREY: f32 = 1024.0;
    const ITEM_STRENGTH: f32 = 4194304.0;
    const ITEM_INVINCIBLE: f32 = 16384.0;
    const ITEM_MARKED: i32 = 6283456;
    const INITPRIO_FINDTARGET: f32 = 4.0;
    const INITPRIO_DROPTOFLOOR: f32 = 5.0;
    /// `setsize`'s boxes: a powerup or health and armour are taller.
    const MINS: [f32; 3] = [-16.0, -16.0, 0.0];
    const TALL: [f32; 3] = [16.0, 16.0, 48.0];
    const SHORT: [f32; 3] = [16.0, 16.0, 32.0];

    let me = env.global(G_SELF);
    let done = |env: &RuleEnv| Ok(Some([env.vm.globals[0]; 3]));
    let fail = |env: &mut RuleEnv| -> anyhow::Result<Option<[u32; 3]>> {
        env.set_global_float(G_FAILED, 1.0);
        env.call(F_REMOVE, &[ent(me)])?;
        Ok(Some([env.vm.globals[0]; 3]))
    };
    let dropped = |env: &mut RuleEnv| -> anyhow::Result<bool> {
        let name = [env.field(me, CLASSNAME)?, 0, 0];
        let head = env.call(F_SUBSTRING, &[name, arg(0.0), arg(7.0)])?;
        Ok(env.vm.string(head[0] as i32) == b"dropped")
    };
    let tall = |env: &RuleEnv, flags: f32| -> anyhow::Result<bool> {
        Ok(bitand(flags, FLAG_POWERUP) != 0.0 || env.field_float(me, HEALTH)? != 0.0 || env.field_float(me, ARMORVALUE)? != 0.0)
    };
    let set_size = |env: &mut RuleEnv, flags: f32| -> anyhow::Result<()> {
        let max = if tall(env, flags)? { TALL } else { SHORT };
        env.call(F_SETSIZE, &[ent(me), vec3(MINS), vec3(max)])?;
        Ok(())
    };
    let (mut itemmodel, defitemmodel, pickupsound) = (a[0], a[1], a[2]);
    let (itemid, itemflags) = (f32::from_bits(a[6][0]), f32::from_bits(a[7][0]));
    env.set_global_float(G_FAILED, 0.0);
    if env.vm.string(itemmodel[0] as i32).is_empty() {
        itemmodel = defitemmodel;
    }
    if dropped(env)? {
        if env.global_true(G_NODROP) {
            return fail(env);
        }
        env.set_field(me, RESET, env.function(F_STDPROC_REMOVE))?;
        env.set_field_float(me, MOVETYPE, MOVETYPE_TOSS)?;
        if env.global_float(G_LIFETIME) > 0.0 {
            let until = env.global_float(G_TIME) + env.global_float(G_LIFETIME);
            env.call(F_FADE, &[ent(me), arg(until), arg(1.0)])?;
        }
        let at = env.field_vector(me, ORIGIN)?;
        env.call(F_TRACELINE, &[at, at, arg(TRACE_MOVE_NORMAL), ent(me)])?;
        if bitand(env.global_float(G_STARTCONTENTS), DPCONTENTS_NODROP) != 0.0 && !env.global_true(G_IGNORE_NODROP) {
            return fail(env);
        }
    } else {
        if !env.global_true(G_PICKUP_ITEMS) {
            return fail(env);
        }
        let name = [env.field(me, CLASSNAME)?, 0, 0];
        if Vm::truth(env.call(F_FORBIDDEN, &[name])?[0]) {
            return fail(env);
        }
        let (refused, text) = if env.global_true(G_TEAMS) { (NOTTEAM, 2) } else { (NOTFREE, 3) };
        if env.field_true(me, refused)? {
            let name = [env.field(me, CLASSNAME)?, 0, 0];
            env.call(F_PRINT, &[env.string(text), name, env.string(4)])?;
            return fail(env);
        }
        if bitand(env.field_float(me, SPAWNFLAGS)?, 1) != 0.0 {
            env.set_field_float(me, NOALIGN, 1.0)?;
        }
        let movetype = if env.field_true(me, NOALIGN)? { MOVETYPE_NONE } else { MOVETYPE_TOSS };
        env.set_field_float(me, MOVETYPE, movetype)?;
        if !env.field_true(me, NOALIGN)? {
            let up = rexuiz_game::quakec::add(env.field_vec(me, ORIGIN)?, [0.0, 0.0, 1.0]);
            env.call(F_SETORIGIN, &[ent(me), vec3(up)])?;
            set_size(env, itemflags)?;
            let drop = env.function(F_DROP_TO_FLOOR);
            env.call(F_INITIALIZE, &[ent(me), [drop, 0, 0], arg(INITPRIO_DROPTOFLOOR)])?;
        }
        env.set_field(me, RESET, env.function(F_ITEM_RESET))?;
        let list = bitor(env.global_float(G_SPAWNED), env.field_float(me, WEAPONS)? as i32);
        env.set_global_float(G_SPAWNED, list);
        let list = bitor(env.global_float(G_SPAWNED_EXTRA), env.field_float(me, WEAPONS_EXTRA)? as i32);
        env.set_global_float(G_SPAWNED_EXTRA, list);
        env.call(F_PRECACHE, &[itemmodel, defitemmodel, pickupsound])?;
        env.call(F_PRECACHE_SOUND, &[env.string(5)])?;
        env.call(F_PRECACHE_SOUND, &[env.string(6)])?;
        if itemid == ITEM_STRENGTH {
            env.call(F_PRECACHE_SOUND, &[env.string(7)])?;
        }
        if itemid == ITEM_INVINCIBLE {
            env.call(F_PRECACHE_SOUND, &[env.string(8)])?;
        }
        if bitand(itemid, ITEM_MARKED) != 0.0 || env.field_float(me, WEAPONS)? != 0.0 || env.field_float(me, WEAPONS_EXTRA)? != 0.0 {
            env.set_field(me, MESSAGE2, env.string(9)[0])?;
        }
    }
    env.set_field_float(me, BOT_PICKUP, 1.0)?;
    env.set_field(me, BOT_EVALFUNC, a[8][0])?;
    env.set_field(me, BOT_BASEVALUE, a[9][0])?;
    if !env.global_true(G_TRACECULL) {
        env.set_field_float(me, CULLTRACEMODE, CULLTRACEMODE_NONE)?;
    }
    env.set_field(me, MDL, itemmodel[0])?;
    env.set_field(me, NOISE, pickupsound[0])?;
    if env.global_true(G_USE_WAIT) && env.field_float(me, WAIT)? != 0.0 {
        env.set_field(me, RESPAWNTIME, env.field(me, WAIT)?)?;
    }
    if !env.field_true(me, RESPAWNTIME)? {
        env.set_field(me, RESPAWNTIME, a[3][0])?;
        env.set_field(me, RESPAWNTIMEJITTER, a[4][0])?;
    }
    env.set_field(me, NETNAME, a[5][0])?;
    env.set_field(me, ITEMS, a[6][0])?;
    env.set_field_float(me, FLAGS, bitor(FLAG_ITEM, itemflags as i32))?;
    let invisible = !env.vm.string(env.field(me, TARGETNAME)? as i32).is_empty() && !env.field_true(me, NOALIGN)?;
    if invisible {
        env.set_field(me, MDL, env.string(S_EMPTY)[0])?;
    } else {
        env.set_field(me, TOUCH, env.function(F_TOUCH))?;
    }
    env.call(F_SETMODEL, &[ent(me), defitemmodel])?;
    env.set_field(me, LOD1, env.field(me, MODELINDEX)?)?;
    env.call(F_SETMODEL, &[ent(me), itemmodel])?;
    env.set_field(me, LOD0, env.field(me, MODELINDEX)?)?;
    if env.field_float(me, LOD0)? != env.field_float(me, LOD1)? {
        env.set_field(me, CUSTOMIZE, env.function(F_CUSTOMIZE))?;
    }
    let mdl = [env.field(me, MDL)?, 0, 0];
    env.call(F_SETMODEL, &[ent(me), mdl])?;
    env.set_field_float(me, EFFECTS, bitor(env.field_float(me, EFFECTS)?, EF_LOWPRECISION))?;
    set_size(env, itemflags)?;
    if bitand(itemflags, FLAG_WEAPON) != 0.0 {
        env.set_field_float(me, MODELFLAGS, bitor(env.field_float(me, MODELFLAGS)?, MF_ROTATE))?;
    }
    if !dropped(env)? && bitand(itemflags, FLAG_WEAPON) != 0.0 {
        env.set_field_float(me, COLORMAP, GREY)?;
    }
    env.call(F_SHOW, &[ent(me), arg(1.0)])?;
    env.set_field_float(me, STATE, 0.0)?;
    if env.field_true(me, TEAM)? {
        if !env.field_true(me, CNT)? {
            env.set_field_float(me, CNT, 1.0)?;
        }
        env.set_field_float(me, EFFECTS, bitor(env.field_float(me, EFFECTS)?, EF_NODRAW))?;
        if env.global(G_LINKER) == 0 {
            let linker = env.call(F_SPAWN, &[])?[0];
            env.set_global(G_LINKER, linker);
            let find = env.function(F_FIND_TEAM);
            env.call(F_INITIALIZE, &[ent(env.global(G_LINKER)), [find, 0, 0], arg(INITPRIO_FINDTARGET)])?;
        }
    } else if bitand(env.field_float(me, FLAGS)?, FLAG_POWERUP) != 0.0
        && env.field_float(me, RESPAWNTIME)? > 0.0
        && !dropped(env)?
        && !env.global_true(G_PER_PLAYER)
    {
        env.call(F_INITIAL_RESPAWN, &[ent(me)])?;
    }
    done(env)
}

/// `footsteps_world_frame_start` (`server/footsteps.qc`), each frame:
/// each living player running on the ground (faster than 0.6 of
/// `sv_maxspeed`, grounded in the last 0.2 s, out of the water, the map
/// not over) steps every 0.3 to 0.4 s, a footstep sound (metal on such
/// surfaces, none where a surface forbids it). `self` is the loop's
/// player, put back at the end; then the next frame hook. Switched by
/// `sv_rust_footsteps`.
pub(super) const FOOTSTEPS_WORLD_FRAME_START: Rule = Rule {
    function: "footsteps_world_frame_start",
    cvar: "sv_rust_footsteps",
    code: 0xd9465563095079f1,
    parms: &[],
    returns: 0,
    fields: &["flags", "classname", "solid", "velocity", "deadflag", "lastground", "nextstep", "waterlevel", "origin", "mins", "maxs"],
    globals: &[
        "self",
        "client_max_count",
        "map_finished",
        "sv_maxspeed",
        "time",
        "trace_dphitq3surfaceflags",
        "footsteps_world_frame_start_next",
    ],
    calls: &["nextent", "vm_num_for_edict", "vlen", "random", "vm_tracebox", "sound_random", "vm_sound"],
    strings: &["misc/metalfootstep0", "misc/footstep0"],
    run: RuleRun::Acts(|env, _| {
        const FLAGS: usize = 0;
        const CLASSNAME: usize = 1;
        const SOLID: usize = 2;
        const VELOCITY: usize = 3;
        const DEADFLAG: usize = 4;
        const LASTGROUND: usize = 5;
        const NEXTSTEP: usize = 6;
        const WATERLEVEL: usize = 7;
        const ORIGIN: usize = 8;
        const MINS: usize = 9;
        const MAXS: usize = 10;
        const G_SELF: usize = 0;
        const G_MAX: usize = 1;
        const G_FINISHED: usize = 2;
        const G_MAXSPEED: usize = 3;
        const G_TIME: usize = 4;
        const G_SURFACEFLAGS: usize = 5;
        const G_NEXT: usize = 6;
        const F_NEXTENT: usize = 0;
        const F_NUM: usize = 1;
        const F_VLEN: usize = 2;
        const F_RANDOM: usize = 3;
        const F_TRACEBOX: usize = 4;
        const F_SOUND_RANDOM: usize = 5;
        const F_SOUND: usize = 6;
        /// `FLAG_CLIENT`, `FLAG_ONGROUND`, `SOLID_NOT`,
        /// `TRACE_MOVE_NOMONSTERS`, `Q3SURFACEFLAG_NOSTEPS`,
        /// `Q3SURFACEFLAG_METALSTEPS`, `CHAN_PLAYER`, `VOL_BASE`,
        /// `ATTN_NORM`; the footstep sounds number 6.
        const FLAG_CLIENT: i32 = 8;
        const FLAG_ONGROUND: i32 = 512;
        const SOLID_NOT: f32 = 0.0;
        const TRACE_MOVE_NOMONSTERS: f32 = 1.0;
        const NOSTEPS: i32 = 8192;
        const METALSTEPS: i32 = 4096;
        const CHAN_PLAYER: f32 = 7.0;
        const VOL_BASE: f32 = 0.7;
        const ATTN_NORM: f32 = 0.5;
        const SOUNDS: f32 = 6.0;
        let oldself = env.global(G_SELF);
        env.set_global(G_SELF, 0);
        loop {
            let e = env.call(F_NEXTENT, &[ent(env.global(G_SELF))])?[0];
            env.set_global(G_SELF, e);
            if e == 0 || !(f32::from_bits(env.call(F_NUM, &[ent(e)])?[0]) <= env.global_float(G_MAX)) {
                break;
            }
            if bitand(env.field_float(e, FLAGS)?, FLAG_CLIENT) == 0.0 || !env.field_is(e, CLASSNAME, b"player")? || env.global_true(G_FINISHED) {
                continue;
            }
            if bitand(env.field_float(e, FLAGS)?, FLAG_ONGROUND) == 0.0 || env.field_float(e, SOLID)? == SOLID_NOT {
                continue;
            }
            let speed = f32::from_bits(env.call(F_VLEN, &[env.field_vector(e, VELOCITY)?])?[0]);
            if !(speed > env.global_float(G_MAXSPEED) * 0.6) || env.field_true(e, DEADFLAG)? {
                continue;
            }
            let time = env.global_float(G_TIME);
            if !(time < env.field_float(e, LASTGROUND)? + 0.2) || !(time > env.field_float(e, NEXTSTEP)?) {
                continue;
            }
            let base = time + 0.3;
            let r = f32::from_bits(env.call(F_RANDOM, &[])?[0]);
            env.set_field_float(e, NEXTSTEP, base + r * 0.1)?;
            if env.field_true(e, WATERLEVEL)? {
                continue;
            }
            env.set_global_float(G_SURFACEFLAGS, 0.0);
            let origin = env.field_vec(e, ORIGIN)?;
            let below = rexuiz_game::quakec::sub(origin, [0.0, 0.0, 1.0]);
            let (at, mins, maxs) = (env.field_vector(e, ORIGIN)?, env.field_vector(e, MINS)?, env.field_vector(e, MAXS)?);
            env.call(F_TRACEBOX, &[at, mins, maxs, vec3(below), arg(TRACE_MOVE_NOMONSTERS), ent(e)])?;
            let surface = env.global_float(G_SURFACEFLAGS);
            if bitand(surface, NOSTEPS) != 0.0 {
                continue;
            }
            let k = if bitand(surface, METALSTEPS) != 0.0 { 0 } else { 1 };
            let name = env.call(F_SOUND_RANDOM, &[env.string(k), arg(SOUNDS)])?;
            let me = env.global(G_SELF);
            env.call(F_SOUND, &[ent(me), arg(CHAN_PLAYER), name, arg(VOL_BASE), arg(ATTN_NORM)])?;
        }
        env.set_global(G_SELF, oldself);
        let next = env.global(G_NEXT);
        env.call_function(next as usize, &[])?;
        Ok(Some([env.vm.globals[0]; 3]))
    }),
};

/// `SPAWNPOINT_SCORE`: a spawn point's score is kept in its `frags`.
const SPAWNPOINT_SCORE: &str = "frags";

/// `spawn_score` (`server/spawn.qc`): spawn point `spot`'s score for
/// client `self`: -1 when it is for another team (`teamcheck`),
/// restricted (1: not for persons, 2: not for bots) or refused by a
/// plugin, else the distance to the nearest other player of
/// `playerlist` (a `chain`; the map's size when none). Switched by
/// `sv_rust_spawn`.
pub(super) const SPAWN_SCORE: Rule = Rule {
    function: "spawn_score",
    cvar: "sv_rust_spawn",
    code: 0x1d3b3fa370b53d39,
    parms: &[1, 1, 1],
    returns: 1,
    fields: &["team", "restriction", "maxs", "mins", "origin", "chain"],
    globals: &["self"],
    calls: &["clienttype", "plugin_spawn_score_good", "vlen"],
    strings: &[],
    run: RuleRun::Acts(|env, a| {
        const TEAM: usize = 0;
        const RESTRICTION: usize = 1;
        const MAXS: usize = 2;
        const MINS: usize = 3;
        const ORIGIN: usize = 4;
        const CHAIN: usize = 5;
        /// `VM_CLIENTTYPE_REAL`.
        const CLIENTTYPE_REAL: f32 = 1.0;
        const REFUSED: Option<[u32; 3]> = Some([(-1.0f32).to_bits(), 0, 0]);
        let (spot, playerlist, teamcheck) = (a[0][0], a[1][0], f32::from_bits(a[2][0]));
        if Vm::truth(a[2][0]) && env.field_float(spot, TEAM)? != teamcheck {
            return Ok(REFUSED);
        }
        let me = env.global(0);
        let refused = if f32::from_bits(env.call(0, &[ent(me)])?[0]) == CLIENTTYPE_REAL { 1.0 } else { 2.0 };
        if env.field_float(spot, RESTRICTION)? == refused {
            return Ok(REFUSED);
        }
        if !Vm::truth(env.call(1, &[ent(spot)])?[0]) {
            return Ok(REFUSED);
        }
        let size = rexuiz_game::quakec::sub(env.field_vec(0, MAXS)?, env.field_vec(0, MINS)?);
        let mut shortest = f32::from_bits(env.call(2, &[vec3(size)])?[0]);
        let mut player = playerlist;
        while player != 0 {
            if player != env.global(0) {
                let gap = rexuiz_game::quakec::sub(env.field_vec(player, ORIGIN)?, env.field_vec(spot, ORIGIN)?);
                let d = f32::from_bits(env.call(2, &[vec3(gap)])?[0]);
                if d < shortest {
                    shortest = d;
                }
            }
            player = env.field(player, CHAIN)?;
        }
        Ok(float(shortest))
    }),
};

/// `spawn_filter_out_of_bad_spots` (`server/spawn.qc`): each spot of the
/// `chain` from `firstspot` scored (`spawn_score`); those allowed and at
/// least `mindist` from everyone chained again, the first returned
/// (none: world). `spawn_allgood` tells whether no allowed spot was too
/// near, `spawn_allbad` whether none was far enough. Switched by
/// `sv_rust_spawn`.
pub(super) const SPAWN_FILTER_OUT_OF_BAD_SPOTS: Rule = Rule {
    function: "spawn_filter_out_of_bad_spots",
    cvar: "sv_rust_spawn",
    code: 0x48760836536d6e83,
    parms: &[1, 1, 1, 1],
    returns: 1,
    fields: &[SPAWNPOINT_SCORE, "chain"],
    globals: &["spawn_allgood", "spawn_allbad"],
    calls: &["spawn_score"],
    strings: &[],
    run: RuleRun::Acts(|env, a| {
        const SCORE: usize = 0;
        const CHAIN: usize = 1;
        const G_ALLGOOD: usize = 0;
        const G_ALLBAD: usize = 1;
        let mindist = f32::from_bits(a[2][0]);
        env.set_global_float(G_ALLGOOD, 1.0);
        env.set_global_float(G_ALLBAD, 1.0);
        let (mut list, mut end) = (0u32, 0u32);
        let mut spot = a[0][0];
        while spot != 0 {
            let score = env.call(0, &[ent(spot), a[1], a[3]])?[0];
            env.set_field(spot, SCORE, score)?;
            if env.field_float(spot, SCORE)? >= 0.0 {
                if env.field_float(spot, SCORE)? < mindist {
                    env.set_global_float(G_ALLGOOD, 0.0);
                } else {
                    env.set_global_float(G_ALLBAD, 0.0);
                    if end != 0 {
                        env.set_field(end, CHAIN, spot)?;
                    }
                    end = spot;
                    if list == 0 {
                        list = spot;
                    }
                }
            }
            spot = env.field(spot, CHAIN)?;
        }
        if end != 0 {
            env.set_field(end, CHAIN, 0)?;
        }
        Ok(Some([list, 0, 0]))
    }),
};

/// `spawn_weighted_point` (`server/spawn.qc`): a spot of the `chain`
/// from `firstspot` drawn at random, each weighing its score bound
/// between `lower` and `upper` to the power `exponent`, times its `cnt`
/// (those scoring below `lower` only when nothing else may be drawn).
/// Switched by `sv_rust_spawn`.
pub(super) const SPAWN_WEIGHTED_POINT: Rule = Rule {
    function: "spawn_weighted_point",
    cvar: "sv_rust_spawn",
    code: 0x5ba06ec913b1a57d,
    parms: &[1, 1, 1, 1],
    returns: 1,
    fields: &[SPAWNPOINT_SCORE, "cnt", "chain"],
    globals: &["random_selection_chosen_ent"],
    calls: &["random_selection_init", "bound", "pow", "random_selection_add"],
    strings: &[],
    run: RuleRun::Acts(|env, a| {
        const SCORE: usize = 0;
        const CNT: usize = 1;
        const CHAIN: usize = 2;
        let lower = f32::from_bits(a[1][0]);
        env.call(0, &[])?;
        let mut spot = a[0][0];
        while spot != 0 {
            let bounded = env.call(1, &[a[1], [env.field(spot, SCORE)?, 0, 0], a[2]])?;
            let weight = f32::from_bits(env.call(2, &[bounded, a[3]])?[0]) * env.field_float(spot, CNT)?;
            let good = if env.field_float(spot, SCORE)? >= lower { 1.0 } else { 0.0 };
            // The QuakeC passes a null string as the float's name.
            env.call(3, &[ent(spot), arg(0.0), [0; 3], arg(weight), arg(good)])?;
            spot = env.field(spot, CHAIN)?;
        }
        Ok(Some([env.global(0), 0, 0]))
    }),
};

/// `spawn_select` (`server/spawn.qc`): where client `self` spawns: a
/// `testplayerstart` if any, else a player start: with `anypoint` any,
/// else one of its team (with team spawns) at least 100 units from
/// everyone (or any allowed), at random or, with chance
/// `g_spawn_furthest`, favouring the farthest; world when none.
/// Switched by `sv_rust_spawn`.
pub(super) const SPAWN_SELECT: Rule = Rule {
    function: "spawn_select",
    cvar: "sv_rust_spawn",
    code: 0xc2db980086285b8a,
    parms: &[1],
    returns: 1,
    fields: &["classname", "team"],
    globals: &["self", "team_teams", "spawn_have_team_spawns", "g_spawn_furthest"],
    calls: &["find", "findchain", "spawn_weighted_point", "spawn_filter_out_of_bad_spots", "random"],
    strings: &["testplayerstart", "player", "info_player_deathmatch"],
    run: RuleRun::Acts(|env, a| {
        const CLASSNAME: usize = 0;
        const TEAM: usize = 1;
        const G_SELF: usize = 0;
        const G_TEAMS: usize = 1;
        const G_TEAM_SPAWNS: usize = 2;
        const G_FURTHEST: usize = 3;
        const F_FIND: usize = 0;
        const F_FINDCHAIN: usize = 1;
        const F_WEIGHTED: usize = 2;
        const F_FILTER: usize = 3;
        const F_RANDOM: usize = 4;
        let anypoint = f32::from_bits(a[0][0]);
        let classname = [env.field_ofs(CLASSNAME), 0, 0];
        let test = env.call(F_FIND, &[ent(0), classname, env.string(0)])?[0];
        if test != 0 {
            return Ok(Some([test, 0, 0]));
        }
        let mut teamcheck = [0f32.to_bits(), 0, 0];
        if anypoint == 0.0 && env.global_float(G_TEAMS) != 0.0 && env.global_float(G_TEAM_SPAWNS) != 0.0 {
            teamcheck = [env.field(env.global(G_SELF), TEAM)?, 0, 0];
        }
        let players = env.call(F_FINDCHAIN, &[classname, env.string(1)])?;
        let firstspot = env.call(F_FINDCHAIN, &[classname, env.string(2)])?;
        let one = arg(1.0);
        let spot = if Vm::truth(a[0][0]) {
            env.call(F_WEIGHTED, &[firstspot, one, one, one])?[0]
        } else {
            let mut spots = env.call(F_FILTER, &[firstspot, players, arg(100.0), teamcheck])?;
            if spots[0] == 0 {
                spots = env.call(F_FILTER, &[firstspot, players, arg(-1.0), teamcheck])?;
            }
            let r = f32::from_bits(env.call(F_RANDOM, &[])?[0]);
            if r > env.global_float(G_FURTHEST) {
                env.call(F_WEIGHTED, &[spots, one, one, one])?[0]
            } else {
                env.call(F_WEIGHTED, &[spots, one, arg(5000.0), arg(5.0)])?[0]
            }
        };
        Ok(Some([spot, 0, 0]))
    }),
};

/// `spawn_select_simple` (`server/spawn.qc`): a spawn point for `self`,
/// of its own (`spawn_select(FALSE)`) or else any. Switched by
/// `sv_rust_spawn`.
pub(super) const SPAWN_SELECT_SIMPLE: Rule = Rule {
    function: "spawn_select_simple",
    cvar: "sv_rust_spawn",
    code: 0x20f3f43f2aeca67f,
    parms: &[],
    returns: 1,
    fields: &[],
    globals: &[],
    calls: &["spawn_select"],
    strings: &[],
    run: RuleRun::Acts(|env, _| {
        let spot = env.call(0, &[arg(0.0)])?[0];
        if spot != 0 {
            return Ok(Some([spot, 0, 0]));
        }
        Ok(Some([env.call(0, &[arg(1.0)])?[0], 0, 0]))
    }),
};

/// `client_kill_now` (`server/client.qc`): client `cl` killed now
/// (`damage`, 100000, `DEATH_KILL`) or, with `_team`, moved to that team
/// (`client_kill_now_team_change`); its kill countdown removed.
/// Switched by `sv_rust_kill`.
pub(super) const CLIENT_KILL_NOW: Rule = Rule {
    function: "client_kill_now",
    cvar: "sv_rust_kill",
    code: 0x5036f2d87279c8b1,
    parms: &[1, 1],
    returns: 0,
    fields: &["killindicator", "origin"],
    globals: &[],
    calls: &["client_kill_now_team_change", "remove", "damage"],
    strings: &[],
    run: RuleRun::Acts(|env, a| {
        const KILLINDICATOR: usize = 0;
        const ORIGIN: usize = 1;
        /// `DEATH_KILL`.
        const DEATH_KILL: f32 = 10006.0;
        let cl = a[0][0];
        if Vm::truth(a[1][0]) {
            env.call(0, &[a[0], a[1]])?;
        } else {
            let origin = env.field_vector(cl, ORIGIN)?;
            env.call(2, &[ent(cl), ent(cl), ent(cl), arg(100000.0), arg(DEATH_KILL), origin, [0; 3]])?;
        }
        let indicator = env.field(cl, KILLINDICATOR)?;
        if indicator != 0 {
            env.call(1, &[ent(indicator)])?;
            env.set_field(cl, KILLINDICATOR, 0)?;
        }
        Ok(Some([env.vm.globals[0]; 3]))
    }),
};

/// `client_kill_now_team_change` (`server/client.qc`): client `cl` to
/// the spectators (`_team` -2), to the best team (-1, `team_join_best`)
/// or to team `_team` (`team_change`). Switched by `sv_rust_kill`.
pub(super) const CLIENT_KILL_NOW_TEAM_CHANGE: Rule = Rule {
    function: "client_kill_now_team_change",
    cvar: "sv_rust_kill",
    code: 0xc7f45a95e50a0058,
    parms: &[1, 1],
    returns: 0,
    fields: &["team"],
    globals: &[],
    calls: &["player_to_spec", "team_join_best", "team_change"],
    strings: &[],
    run: RuleRun::Acts(|env, a| {
        const TEAM: usize = 0;
        let (cl, team) = (a[0][0], f32::from_bits(a[1][0]));
        if team == -2.0 {
            env.call(0, &[a[0]])?;
        } else if team == -1.0 {
            env.set_field_float(cl, TEAM, -1.0)?;
            env.call(1, &[a[0], arg(0.0)])?;
        } else {
            env.call(2, &[a[0], a[1], arg(0.0)])?;
        }
        Ok(Some([env.vm.globals[0]; 3]))
    }),
};

/// `spectator_player_stop` (`server/spectator.qc`): `self` stops
/// watching a player: the watched one's spectator list updated
/// (`player_info_spec_update`), its camera and data back on itself.
/// Switched by `sv_rust_spectator`.
pub(super) const SPECTATOR_PLAYER_STOP: Rule = Rule {
    function: "spectator_player_stop",
    cvar: "sv_rust_spectator",
    code: 0x7a8e6ba74b186f34,
    parms: &[],
    returns: 0,
    fields: &["clientcamera", "enemy", "clientdataent"],
    globals: &["self"],
    calls: &["player_info_spec_update"],
    strings: &[],
    run: RuleRun::Acts(|env, _| {
        const CAMERA: usize = 0;
        const ENEMY: usize = 1;
        const DATAENT: usize = 2;
        let me = env.global(0);
        if env.field(me, CAMERA)? == me {
            return Ok(Some([env.vm.globals[0]; 3]));
        }
        let enemy = env.field(me, ENEMY)?;
        if enemy != 0 {
            env.call(0, &[ent(enemy)])?;
        }
        env.set_field(me, ENEMY, 0)?;
        env.set_field(me, DATAENT, me)?;
        env.set_field(me, CAMERA, me)?;
        Ok(Some([env.vm.globals[0]; 3]))
    }),
};

/// `spectator_update` (`server/spectator.qc`): 1 when `self` watches
/// another entity that is a player, else 0. Switched by
/// `sv_rust_spectator`.
pub(super) const SPECTATOR_UPDATE: Rule = Rule {
    function: "spectator_update",
    cvar: "sv_rust_spectator",
    code: 0xe5253ec1478f648d,
    parms: &[],
    returns: 1,
    fields: &["enemy", "classname"],
    globals: &["self"],
    calls: &[],
    strings: &[],
    run: RuleRun::Acts(|env, _| {
        let me = env.global(0);
        let enemy = env.field(me, 0)?;
        if enemy == 0 || enemy == me || !env.field_is(enemy, 1, b"player")? {
            return Ok(float(0.0));
        }
        Ok(float(1.0))
    }),
};

/// `player_info_detach` (`server/player/info.qc`): `self`'s info entity
/// (`entcs`) and its weapon entity removed. Switched by
/// `sv_rust_player_info`.
pub(super) const PLAYER_INFO_DETACH: Rule = Rule {
    function: "player_info_detach",
    cvar: "sv_rust_player_info",
    code: 0x031c352498a087bc,
    parms: &[],
    returns: 0,
    fields: &["entcs", "weaponentity"],
    globals: &["self"],
    calls: &["remove"],
    strings: &[],
    run: RuleRun::Acts(|env, _| {
        let me = env.global(0);
        let cs = env.field(me, 0)?;
        if cs != 0 {
            let weapon = env.field(cs, 1)?;
            if weapon != 0 {
                env.call(0, &[ent(weapon)])?;
            }
            let cs = env.field(me, 0)?;
            env.call(0, &[ent(cs)])?;
            env.set_field(me, 0, 0)?;
        }
        Ok(Some([env.vm.globals[0]; 3]))
    }),
};

/// `spectator_camera_setup` (`server/spectator.qc`): `self`'s camera and
/// data from the mode's `spectator_camera_adjust_func` (itself when none
/// or when it gives none). Switched by `sv_rust_spectator`.
pub(super) const SPECTATOR_CAMERA_SETUP: Rule = Rule {
    function: "spectator_camera_setup",
    cvar: "sv_rust_spectator",
    code: 0xb60f2609dec57403,
    parms: &[],
    returns: 0,
    fields: &["clientcamera", "clientdataent"],
    globals: &["self", "spectator_camera_adjust_func"],
    calls: &[],
    strings: &[],
    run: RuleRun::Acts(|env, _| {
        let me = env.global(0);
        let adjust = env.global(1);
        let mut e = me;
        if adjust != 0 {
            e = env.call_function(adjust as usize, &[ent(me)])?[0];
            if e == 0 {
                e = env.global(0);
            }
        }
        let me = env.global(0);
        env.set_field(me, 1, e)?;
        env.set_field(me, 0, e)?;
        Ok(Some([env.vm.globals[0]; 3]))
    }),
};

/// `weapon_model_exterior_dlc_reset` (`server/weapon/model.qc`), once a
/// DLC brings models: the weapon model others see on player
/// `self.owner` set again: its `o_` model if the file exists, else its
/// `v_` one (none without a weapon), attached to the player's (or its
/// akimbo owner's) tag for its hand (`akimbo_active`, 0 for the main
/// one), hidden without a tag. Switched by `sv_rust_weapon_model`.
pub(super) const WEAPON_MODEL_EXTERIOR_DLC_RESET: Rule = Rule {
    function: "weapon_model_exterior_dlc_reset",
    cvar: "sv_rust_weapon_model",
    code: 0xe3a40fbe491c6d9f,
    parms: &[],
    returns: 0,
    fields: &["owner", "weaponname", "angles", "oldorigin", "tag_index", "model"],
    globals: &["self"],
    calls: &["vm_strcat", "file_exists", "setmodel", "akimbo_owner", "akimbo_active", "weapon_model_attach_to_player"],
    strings: &["", "models/weapons/o_", ".md3", "models/weapons/v_"],
    run: RuleRun::Acts(|env, _| {
        const OWNER: usize = 0;
        const WEAPONNAME: usize = 1;
        const ANGLES: usize = 2;
        const OLDORIGIN: usize = 3;
        const TAG_INDEX: usize = 4;
        const MODEL: usize = 5;
        const G_SELF: usize = 0;
        const F_STRCAT: usize = 0;
        const F_FILE_EXISTS: usize = 1;
        const F_SETMODEL: usize = 2;
        const F_AKIMBO_OWNER: usize = 3;
        const F_AKIMBO_ACTIVE: usize = 4;
        const F_ATTACH: usize = 5;
        let me = env.global(G_SELF);
        let owner = env.field(me, OWNER)?;
        let name = env.field(owner, WEAPONNAME)?;
        if !env.vm.string(name as i32).is_empty() {
            let s = env.call(F_STRCAT, &[env.string(1), [name, 0, 0], env.string(2)])?;
            if Vm::truth(env.call(F_FILE_EXISTS, &[s])?[0]) {
                let me = env.global(G_SELF);
                env.call(F_SETMODEL, &[ent(me), s])?;
            } else {
                let me = env.global(G_SELF);
                let name = env.field(env.field(me, OWNER)?, WEAPONNAME)?;
                let v = env.call(F_STRCAT, &[env.string(3), [name, 0, 0], env.string(2)])?;
                let me = env.global(G_SELF);
                env.call(F_SETMODEL, &[ent(me), v])?;
            }
        } else {
            let empty = env.string(0)[0];
            env.set_field(me, MODEL, empty)?;
        }
        let me = env.global(G_SELF);
        let ao = env.call(F_AKIMBO_OWNER, &[ent(env.field(me, OWNER)?)])?;
        let me = env.global(G_SELF);
        let mut hand = f32::from_bits(env.call(F_AKIMBO_ACTIVE, &[ent(env.field(me, OWNER)?)])?[0]);
        if hand < 2.0 {
            hand = 0.0;
        }
        let me = env.global(G_SELF);
        env.set_field_vec(me, ANGLES, [0.0; 3])?;
        env.call(F_ATTACH, &[ent(me), ao, arg(hand)])?;
        let me = env.global(G_SELF);
        let angles = env.field_vec(me, ANGLES)?;
        env.set_field_vec(me, OLDORIGIN, angles)?;
        if !env.field_true(me, TAG_INDEX)? {
            let empty = env.string(0)[0];
            env.set_field(me, MODEL, empty)?;
        }
        Ok(Some([env.vm.globals[0]; 3]))
    }),
};

/// `plugin_player_spawn_spot` (`server/plugin.qh`), the default when no
/// mode picks spawns: `spawn_select_simple()`. Switched by
/// `sv_rust_spawn`.
pub(super) const PLUGIN_PLAYER_SPAWN_SPOT: Rule = Rule {
    function: "plugin_player_spawn_spot",
    cvar: "sv_rust_spawn",
    code: 0x8532b22b836b2a5f,
    parms: &[],
    returns: 1,
    fields: &[],
    globals: &[],
    calls: &["spawn_select_simple"],
    strings: &[],
    run: RuleRun::Acts(|env, _| Ok(Some([env.call(0, &[])?[0], 0, 0]))),
};

/// `float(entity e, string s) weapon_gettagindex` (`server/weapon.qc`):
/// tag `s` of `e`'s model, else `tag_<s>`; 0 when neither is there.
/// Switched by `sv_rust_weapon_model`.
pub(super) const WEAPON_GETTAGINDEX: Rule = Rule {
    function: "weapon_gettagindex",
    cvar: "sv_rust_weapon_model",
    code: 0xd9e9a8d045116ae9,
    parms: &[1, 1],
    returns: 1,
    fields: &[],
    globals: &[],
    calls: &["gettagindex", "vm_strcat"],
    strings: &["tag_"],
    run: RuleRun::Acts(|env, a| {
        let t = env.call(0, &[a[0], a[1]])?[0];
        if Vm::truth(t) {
            return Ok(Some([t, 0, 0]));
        }
        let name = env.call(1, &[env.string(0), a[1]])?;
        Ok(Some([env.call(0, &[a[0], name])?[0], 0, 0]))
    }),
};

/// `weapon_setattachment(e1, e2, s)` (`server/weapon.qc`): `e1` attached
/// to `e2`'s tag `s`, else to `tag_<s>`. Switched by
/// `sv_rust_weapon_model`, as `weapon_model_dlc_reset`.
pub(super) const WEAPON_SETATTACHMENT: Rule = Rule {
    function: "weapon_setattachment",
    cvar: "sv_rust_weapon_model",
    code: 0x5afa240f8a667f13,
    parms: &[1, 1, 1],
    returns: 0,
    fields: &["tag_index"],
    globals: &[],
    calls: &["setattachment", "vm_strcat"],
    strings: &["tag_"],
    run: RuleRun::Acts(|env, a| {
        env.call(0, &[a[0], a[1], a[2]])?;
        if !env.field_true(a[0][0], 0)? {
            let name = env.call(1, &[env.string(0), a[2]])?;
            env.call(0, &[a[0], a[1], name])?;
        }
        Ok(Some([env.vm.globals[0]; 3]))
    }),
};

/// `weapon_model_dlc_reset` (`server/weapon/model.qc`), once a DLC brings
/// models: `self`'s view weapon attached again to its `weapon` tag.
pub(super) const WEAPON_MODEL_DLC_RESET: Rule = Rule {
    function: "weapon_model_dlc_reset",
    cvar: "sv_rust_weapon_model",
    code: 0x3136b6854fbaaf33,
    parms: &[],
    returns: 0,
    fields: &["weaponentity"],
    globals: &["self"],
    calls: &["setattachment"],
    strings: &["weapon"],
    run: RuleRun::Acts(|env, _| {
        let me = env.global(0);
        let weapon = env.field(me, 0)?;
        env.call(0, &[ent(weapon), ent(me), env.string(0)])?;
        Ok(Some([env.vm.globals[0]; 3]))
    }),
};
