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
