//! Entities sent to the clients' CSQC (`SendEntity` functions), called
//! by the engine for each entity a client sees, each frame it changes:
//! projectiles (`server/projectile.qc`) and models
//! (`server/model.qc`). Each writes to `MSG_ENTITY` and returns `TRUE`.
//! Switched by `sv_rust_send`.

use super::arg;
use crate::vm::{Rule, RuleEnv, RuleRun};
use rexuiz_game::quakec::{bitand, bitor};

/// The `vm_WriteByte` to `vm_WriteString` built-ins, in this order, in
/// each rule's `calls`.
const WRITE_BYTE: usize = 0;
const WRITE_CHAR: usize = 1;
const WRITE_SHORT: usize = 2;
const WRITE_COORD: usize = 3;
const WRITE_ANGLE: usize = 4;
const WRITE_STRING: usize = 5;
const WRITES: [&str; 6] = ["vm_WriteByte", "vm_WriteChar", "vm_WriteShort", "vm_WriteCoord", "vm_WriteAngle", "vm_WriteString"];

/// `Write*(MSG_ENTITY, v)`, `MSG_ENTITY` being the rule's global 1.
fn write(env: &mut RuleEnv, kind: usize, v: u32) -> anyhow::Result<()> {
    let msg = [env.global(1), 0, 0];
    env.call(kind, &[msg, [v, 0, 0]])?;
    Ok(())
}

/// `projectile_send(to, sf)`: projectile `self` sent. Of the flags
/// asked (`sf & 23`: 1 position, 2 type, 4 angles, 16 team), angles go
/// only for projectiles sending them; one teleported in the last two
/// ticks adds 32 (where it came from, otherwise its teleport is
/// forgotten); one the client animates adds 128 (velocity and gravity
/// instead, 8 if it bounces: `MOVETYPE_BOUNCEMISSILE` 11 or `_BOUNCE`
/// 10); on the ground 64; without a team (`team <= 0`) no 16. Written:
/// `NET_CSQC_PROJECTILE` (11), the flags, then each part asked.
pub(super) const PROJECTILE_SEND: Rule = Rule {
    function: "projectile_send",
    cvar: "sv_rust_send",
    code: 0xc61ec0b9aa1031d9,
    parms: &[1, 1],
    returns: 1,
    fields: &[
        "teleport_time",
        "csqcprojectile_clientanimate",
        "movetype",
        "csqcprojectile_sendangles",
        "flags",
        "team",
        "origin",
        "velocity",
        "gravity",
        "oldorigin",
        "csqcprojectile_type",
        "angles",
    ],
    globals: &["self", "MSG_ENTITY", "time", "sys_ticrate"],
    calls: &WRITES,
    strings: &[],
    run: RuleRun::Acts(|env, a| {
        const TELEPORT_TIME: usize = 0;
        const CLIENTANIMATE: usize = 1;
        const MOVETYPE: usize = 2;
        const SENDANGLES: usize = 3;
        const FLAGS: usize = 4;
        const TEAM: usize = 5;
        const ORIGIN: usize = 6;
        const VELOCITY: usize = 7;
        const GRAVITY: usize = 8;
        const OLDORIGIN: usize = 9;
        const TYPE: usize = 10;
        const ANGLES: usize = 11;
        let me = env.global(0);
        let mut sf = bitand(f32::from_bits(a[1][0]), 23);
        if env.field_true(me, TELEPORT_TIME)? {
            if env.field_float(me, TELEPORT_TIME)? >= env.global_float(2) - env.global_float(3) * 2.0 {
                sf = bitor(sf, 32);
            } else {
                env.set_field_float(me, TELEPORT_TIME, 0.0)?;
            }
        }
        if env.field_true(me, CLIENTANIMATE)? {
            sf = bitor(bitand(sf, -5), 128);
            let movetype = env.field_float(me, MOVETYPE)?;
            if movetype == 11.0 || movetype == 10.0 {
                sf = bitor(sf, 8);
            }
        } else if !env.field_true(me, SENDANGLES)? {
            sf = bitand(sf, -5);
        }
        if bitand(env.field_float(me, FLAGS)?, 512) != 0.0 {
            sf = bitor(sf, 64);
        }
        if env.field_float(me, TEAM)? <= 0.0 {
            sf = bitand(sf, -17);
        }
        write(env, WRITE_BYTE, 11f32.to_bits())?;
        write(env, WRITE_BYTE, sf.to_bits())?;
        let me = env.global(0);
        let has = |bit: i32| bitand(sf, bit) != 0.0;
        if has(1) {
            for v in env.field_vector(me, ORIGIN)? {
                write(env, WRITE_COORD, v)?;
            }
            if has(128) {
                for v in env.field_vector(me, VELOCITY)? {
                    write(env, WRITE_COORD, v)?;
                }
                write(env, WRITE_COORD, env.field(me, GRAVITY)?)?;
            } else if has(32) {
                write(env, WRITE_COORD, env.field(me, TELEPORT_TIME)?)?;
                for v in env.field_vector(me, OLDORIGIN)? {
                    write(env, WRITE_COORD, v)?;
                }
            }
        }
        if has(2) {
            write(env, WRITE_BYTE, env.field(me, TYPE)?)?;
            if has(16) {
                write(env, WRITE_CHAR, env.field(me, TEAM)?)?;
            }
        }
        if has(4) {
            for v in env.field_vector(me, ANGLES)? {
                write(env, WRITE_COORD, v)?;
            }
        }
        Ok(Some(arg(1.0)))
    }),
};

/// `model_client_send(to, sf)`: model `self` sent. Of the flags asked
/// (`sf & 15`: 1 colormap, 2 position, 4 angles, 8 model and its
/// properties), angles only go when turned (adds 16), the size when
/// solid and sized (32), the colormap when set (64). Written:
/// `NET_CSQC_MODEL` (15), the flags, then each part asked; the
/// background music script's envelope when it has one (attack, decay,
/// release in 64ths, sustain and `lip` in 255ths, rounded down).
pub(super) const MODEL_CLIENT_SEND: Rule = Rule {
    function: "model_client_send",
    cvar: "sv_rust_send",
    code: 0x70f85563d1a01f42,
    parms: &[1, 1],
    returns: 1,
    fields: &[
        "angles",
        "solid",
        "mins",
        "maxs",
        "colormap",
        "origin",
        "modelindex",
        "alpha",
        "scale",
        "bgmscript",
        "bgmscriptattack",
        "bgmscriptdecay",
        "bgmscriptsustain",
        "bgmscriptrelease",
        "movedir",
        "lip",
    ],
    globals: &["self", "MSG_ENTITY"],
    calls: &WRITES,
    strings: &[],
    run: RuleRun::Acts(|env, a| {
        const ANGLES: usize = 0;
        const SOLID: usize = 1;
        const MINS: usize = 2;
        const MAXS: usize = 3;
        const COLORMAP: usize = 4;
        const ORIGIN: usize = 5;
        const MODELINDEX: usize = 6;
        const ALPHA: usize = 7;
        const SCALE: usize = 8;
        const BGMSCRIPT: usize = 9;
        const ATTACK: usize = 10;
        const DECAY: usize = 11;
        const SUSTAIN: usize = 12;
        const RELEASE: usize = 13;
        const MOVEDIR: usize = 14;
        const LIP: usize = 15;
        let me = env.global(0);
        let mut sf = bitand(f32::from_bits(a[1][0]), 15);
        if env.field_vec(me, ANGLES)? != [0.0; 3] {
            sf = bitor(sf, 16);
        }
        if env.field_true(me, SOLID)? && (env.field_vec(me, MINS)? != [0.0; 3] || env.field_vec(me, MAXS)? != [0.0; 3]) {
            sf = bitor(sf, 32);
        }
        if env.field_float(me, COLORMAP)? != 0.0 {
            sf = bitor(sf, 64);
        }
        write(env, WRITE_BYTE, 15f32.to_bits())?;
        write(env, WRITE_BYTE, sf.to_bits())?;
        let me = env.global(0);
        let has = |bit: i32| bitand(sf, bit) != 0.0;
        if has(1) && has(64) {
            write(env, WRITE_SHORT, env.field(me, COLORMAP)?)?;
        }
        if has(2) {
            for v in env.field_vector(me, ORIGIN)? {
                write(env, WRITE_COORD, v)?;
            }
        }
        if has(4) && has(16) {
            for v in env.field_vector(me, ANGLES)? {
                write(env, WRITE_ANGLE, v)?;
            }
        }
        if has(8) {
            write(env, WRITE_SHORT, env.field(me, MODELINDEX)?)?;
            write(env, WRITE_BYTE, env.field(me, SOLID)?)?;
            write(env, WRITE_COORD, env.field(me, ALPHA)?)?;
            write(env, WRITE_COORD, env.field(me, SCALE)?)?;
            if has(32) {
                for k in [MINS, MAXS] {
                    for v in env.field_vector(me, k)? {
                        write(env, WRITE_COORD, v)?;
                    }
                }
            }
            let script = env.field(me, BGMSCRIPT)?;
            write(env, WRITE_STRING, script)?;
            if !env.vm.string(env.field(me, BGMSCRIPT)? as i32).is_empty() {
                for (k, scale) in [(ATTACK, 64.0), (DECAY, 64.0), (SUSTAIN, 255.0), (RELEASE, 64.0)] {
                    let v = (env.field_float(me, k)? * scale).floor();
                    write(env, WRITE_BYTE, v.to_bits())?;
                }
                for v in env.field_vector(me, MOVEDIR)? {
                    write(env, WRITE_COORD, v)?;
                }
                let v = (env.field_float(me, LIP)? * 255.0).floor();
                write(env, WRITE_BYTE, v.to_bits())?;
            }
        }
        Ok(Some(arg(1.0)))
    }),
};

/// `effect_model_send(to, sf)` (`server/effect.qc`): model effect `self`
/// sent whole: `NET_CSQC_MODELEFFECT` (16), which motions follow (1
/// moving, 2 turned, 4 spinning), its model, skin, frame and origin,
/// those motions, then its scale and growth (`dmg`) in 256ths, its
/// teleport and fade times in hundredths, its alpha in 255ths.
pub(super) const EFFECT_MODEL_SEND: Rule = Rule {
    function: "effect_model_send",
    cvar: "sv_rust_send",
    code: 0x9a84882623d27170,
    parms: &[1, 1],
    returns: 1,
    fields: &["velocity", "angles", "avelocity", "modelindex", "skin", "frame", "origin", "scale", "dmg", "teleport_time", "fade_time", "alpha"],
    globals: &["self", "MSG_ENTITY"],
    calls: &WRITES,
    strings: &[],
    run: RuleRun::Acts(|env, _| {
        const VELOCITY: usize = 0;
        const ANGLES: usize = 1;
        const AVELOCITY: usize = 2;
        const MODELINDEX: usize = 3;
        const SKIN: usize = 4;
        const FRAME: usize = 5;
        const ORIGIN: usize = 6;
        write(env, WRITE_BYTE, 16f32.to_bits())?;
        let me = env.global(0);
        let mut f = 0.0;
        for (k, bit) in [(VELOCITY, 1), (ANGLES, 2), (AVELOCITY, 4)] {
            if env.field_vec(me, k)? != [0.0; 3] {
                f = bitor(f, bit);
            }
        }
        write(env, WRITE_BYTE, f32::to_bits(f))?;
        write(env, WRITE_SHORT, env.field(me, MODELINDEX)?)?;
        write(env, WRITE_BYTE, env.field(me, SKIN)?)?;
        write(env, WRITE_BYTE, env.field(me, FRAME)?)?;
        for v in env.field_vector(me, ORIGIN)? {
            write(env, WRITE_COORD, v)?;
        }
        for (k, bit) in [(VELOCITY, 1), (ANGLES, 2), (AVELOCITY, 4)] {
            if bitand(f, bit) != 0.0 {
                for v in env.field_vector(me, k)? {
                    write(env, WRITE_COORD, v)?;
                }
            }
        }
        // `scale`, `dmg`, `teleport_time`, `fade_time`, `alpha`.
        for (k, kind, unit) in [(7, WRITE_SHORT, 256.0), (8, WRITE_SHORT, 256.0), (9, WRITE_BYTE, 100.0), (10, WRITE_BYTE, 100.0), (11, WRITE_BYTE, 255.0)] {
            let v: f32 = env.field_float(me, k)? * unit;
            write(env, kind, v.to_bits())?;
        }
        Ok(Some(arg(1.0)))
    }),
};

/// `teleport_prediction_send(to, sf)` (`server/teleport.qc`): teleporter
/// `self` sent for the client to predict it: `NET_CSQC_TELEPORT_PREDICTION`
/// (45), its number, model, origin and size, its exit speed (-2 when
/// keeping speed, `spawnflags & 2`; -1 without `speed`), its target's
/// origin and pitch and yaw, then the teleport settings
/// (`g_teleport_keep_velocity`, `_crouch`, `g_teleport_time`); all as
/// coordinates.
pub(super) const TELEPORT_PREDICTION_SEND: Rule = Rule {
    function: "teleport_prediction_send",
    cvar: "sv_rust_send",
    code: 0x14fc8afc5e143d49,
    parms: &[1, 1],
    returns: 1,
    fields: &["modelindex", "origin", "mins", "maxs", "spawnflags", "speed_str", "speed", "enemy", "angles"],
    globals: &["self", "MSG_ENTITY", "g_teleport_keep_velocity", "g_teleport_keep_velocity_crouch", "g_teleport_time"],
    calls: &["vm_WriteByte", "vm_WriteChar", "vm_WriteShort", "vm_WriteCoord", "vm_WriteAngle", "vm_WriteString", "vm_num_for_edict"],
    strings: &[],
    run: RuleRun::Acts(|env, _| {
        const MODELINDEX: usize = 0;
        const ORIGIN: usize = 1;
        const MINS: usize = 2;
        const MAXS: usize = 3;
        const SPAWNFLAGS: usize = 4;
        const SPEED_STR: usize = 5;
        const SPEED: usize = 6;
        const ENEMY: usize = 7;
        const ANGLES: usize = 8;
        write(env, WRITE_BYTE, 45f32.to_bits())?;
        let me = env.global(0);
        let number = env.call(6, &[[me, 0, 0]])?;
        write(env, WRITE_COORD, number[0])?;
        write(env, WRITE_COORD, env.field(me, MODELINDEX)?)?;
        for k in [ORIGIN, MINS, MAXS] {
            for v in env.field_vector(me, k)? {
                write(env, WRITE_COORD, v)?;
            }
        }
        let speed = if bitand(env.field_float(me, SPAWNFLAGS)?, 2) != 0.0 {
            (-2f32).to_bits()
        } else if env.vm.string(env.field(me, SPEED_STR)? as i32).is_empty() {
            (-1f32).to_bits()
        } else {
            env.field(me, SPEED)?
        };
        write(env, WRITE_COORD, speed)?;
        let enemy = env.field(me, ENEMY)?;
        for v in env.field_vector(enemy, ORIGIN)? {
            write(env, WRITE_COORD, v)?;
        }
        let angles = env.field_vector(enemy, ANGLES)?;
        write(env, WRITE_COORD, angles[0])?;
        write(env, WRITE_COORD, angles[1])?;
        for g in 2..5 {
            write(env, WRITE_COORD, env.global(g))?;
        }
        Ok(Some(arg(1.0)))
    }),
};

/// `trigger_push_prediction_send(to, sf)` (`server/trigger_push.qc`):
/// jump pad `self` sent for the client to predict it:
/// `NET_CSQC_TRIGGER_PUSH_PREDICTION` (46), its model, origin and size,
/// its target's center, its height; for a `trigger_push_velocity` a 1
/// and its flags, count and speed, otherwise a 0; then
/// `g_trigger_push_use_trigger_origin`.
pub(super) const TRIGGER_PUSH_PREDICTION_SEND: Rule = Rule {
    function: "trigger_push_prediction_send",
    cvar: "sv_rust_send",
    code: 0x7bd459a4eb920fc9,
    parms: &[1, 1],
    returns: 1,
    fields: &["modelindex", "origin", "mins", "maxs", "enemy", "height", "classname", "spawnflags", "count", "speed"],
    globals: &["self", "MSG_ENTITY", "g_trigger_push_use_trigger_origin"],
    calls: &WRITES,
    strings: &[],
    run: RuleRun::Acts(|env, _| {
        const MODELINDEX: usize = 0;
        const ORIGIN: usize = 1;
        const MINS: usize = 2;
        const MAXS: usize = 3;
        const ENEMY: usize = 4;
        const HEIGHT: usize = 5;
        const CLASSNAME: usize = 6;
        write(env, WRITE_BYTE, 46f32.to_bits())?;
        let me = env.global(0);
        write(env, WRITE_COORD, env.field(me, MODELINDEX)?)?;
        for k in [ORIGIN, MINS, MAXS] {
            for v in env.field_vector(me, k)? {
                write(env, WRITE_COORD, v)?;
            }
        }
        // `enemy.origin + (enemy.mins + enemy.maxs) * 0.5`.
        let enemy = env.field(me, ENEMY)?;
        let (origin, mins, maxs) = (env.field_vec(enemy, ORIGIN)?, env.field_vec(enemy, MINS)?, env.field_vec(enemy, MAXS)?);
        for i in 0..3 {
            write(env, WRITE_COORD, (origin[i] + (mins[i] + maxs[i]) * 0.5).to_bits())?;
        }
        write(env, WRITE_COORD, env.field(me, HEIGHT)?)?;
        if env.field_is(me, CLASSNAME, b"trigger_push_velocity")? {
            write(env, WRITE_BYTE, 1f32.to_bits())?;
            for k in 7..10 {
                write(env, WRITE_COORD, env.field(me, k)?)?;
            }
        } else {
            write(env, WRITE_BYTE, 0)?;
        }
        write(env, WRITE_COORD, env.global(2))?;
        Ok(Some(arg(1.0)))
    }),
};

/// `game_status_send(to, sf)` (`server/game/status.qc`): the game status
/// line sent: `NET_CSQC_GAMESTATUS` (25), the flags, then for 1 its four
/// texts (`message`, `target`, `target2`, `target3`), for 2 its alpha in
/// tenths.
pub(super) const GAME_STATUS_SEND: Rule = Rule {
    function: "game_status_send",
    cvar: "sv_rust_send",
    code: 0xa720153e1a5b9e1c,
    parms: &[1, 1],
    returns: 1,
    fields: &["message", "target", "target2", "target3", "alpha"],
    globals: &["self", "MSG_ENTITY"],
    calls: &WRITES,
    strings: &[],
    run: RuleRun::Acts(|env, a| {
        let sf = f32::from_bits(a[1][0]);
        write(env, WRITE_BYTE, 25f32.to_bits())?;
        write(env, WRITE_BYTE, a[1][0])?;
        let me = env.global(0);
        if bitand(sf, 1) != 0.0 {
            for k in 0..4 {
                write(env, WRITE_STRING, env.field(me, k)?)?;
            }
        }
        if bitand(sf, 2) != 0.0 {
            write(env, WRITE_BYTE, (env.field_float(me, 4)? * 10.0).to_bits())?;
        }
        Ok(Some(arg(1.0)))
    }),
};

/// `warpzone_send(to, sf)` (`server/warpzone.qc`): warpzone `self` sent
/// whole: `NET_CSQC_WARPZONE` (32), its origin, model and size, its
/// scale in 16ths (`bound(1, …, 255)`), its own and its target's origin
/// and angles, then its number.
pub(super) const WARPZONE_SEND: Rule = Rule {
    function: "warpzone_send",
    cvar: "sv_rust_send",
    code: 0x8ef368c4f9b8ebde,
    parms: &[1, 1],
    returns: 1,
    fields: &["origin", "modelindex", "mins", "maxs", "scale", "warpzone_origin", "warpzone_angles", "warpzone_targetorigin", "warpzone_targetangles"],
    globals: &["self", "MSG_ENTITY"],
    calls: &["vm_WriteByte", "vm_WriteChar", "vm_WriteShort", "vm_WriteCoord", "vm_WriteAngle", "vm_WriteString", "vm_num_for_edict"],
    strings: &[],
    run: RuleRun::Acts(|env, _| {
        const ORIGIN: usize = 0;
        const MODELINDEX: usize = 1;
        const MINS: usize = 2;
        const MAXS: usize = 3;
        const SCALE: usize = 4;
        write(env, WRITE_BYTE, 32f32.to_bits())?;
        let me = env.global(0);
        for v in env.field_vector(me, ORIGIN)? {
            write(env, WRITE_COORD, v)?;
        }
        write(env, WRITE_SHORT, env.field(me, MODELINDEX)?)?;
        for k in [MINS, MAXS] {
            for v in env.field_vector(me, k)? {
                write(env, WRITE_COORD, v)?;
            }
        }
        let scale = rexuiz_game::quakec::bound(1.0, env.field_float(me, SCALE)? * 16.0, 255.0);
        write(env, WRITE_BYTE, scale.to_bits())?;
        for k in 5..9 {
            for v in env.field_vector(me, k)? {
                write(env, WRITE_COORD, v)?;
            }
        }
        let number = env.call(6, &[[me, 0, 0]])?;
        write(env, WRITE_COORD, number[0])?;
        Ok(Some(arg(1.0)))
    }),
};

/// `score_info_send(to, sf)` (`server/score.qc`): the score columns
/// sent: `NET_CSQC_SCORES_INFO` (2), the game type, then each of the 20
/// player columns' label and flags (empty and 0 when hidden,
/// `SCORE_FLAG_HIDDEN` 32), then each of the 2 team columns' label and
/// flags. The arrays are read through their accessors.
pub(super) const SCORE_INFO_SEND: Rule = Rule {
    function: "score_info_send",
    cvar: "sv_rust_send",
    code: 0xad6ab05682fd34a9,
    parms: &[1, 1],
    returns: 1,
    fields: &[],
    globals: &["self", "MSG_ENTITY", "game_type"],
    calls: &["vm_WriteByte", "vm_WriteChar", "vm_WriteShort", "vm_WriteCoord", "vm_WriteAngle", "vm_WriteString", "score_flags##GET", "score_label##GET", "score_team_label##GET", "score_team_flags##GET"],
    strings: &[""],
    run: RuleRun::Acts(|env, _| {
        const F_FLAGS: usize = 6;
        const F_LABEL: usize = 7;
        const F_TEAM_LABEL: usize = 8;
        const F_TEAM_FLAGS: usize = 9;
        write(env, WRITE_BYTE, 2f32.to_bits())?;
        write(env, WRITE_BYTE, env.global(2))?;
        for i in 0..20 {
            let flags = env.call(F_FLAGS, &[arg(i as f32)])?;
            if bitand(f32::from_bits(flags[0]), 32) != 0.0 {
                write(env, WRITE_STRING, env.string(0)[0])?;
                write(env, WRITE_BYTE, 0)?;
            } else {
                let label = env.call(F_LABEL, &[arg(i as f32)])?;
                write(env, WRITE_STRING, label[0])?;
                write(env, WRITE_BYTE, flags[0])?;
            }
        }
        for i in 0..2 {
            let label = env.call(F_TEAM_LABEL, &[arg(i as f32)])?;
            write(env, WRITE_STRING, label[0])?;
            let flags = env.call(F_TEAM_FLAGS, &[arg(i as f32)])?;
            write(env, WRITE_BYTE, flags[0])?;
        }
        Ok(Some(arg(1.0)))
    }),
};

/// `client_init_send(to, sf)` (`server/client.qc`): the server's
/// settings sent to client `to`'s CSQC: `NET_CSQC_INIT` (12), the flags
/// (a short), then for 1 the weapons (`weapon_info_send`); 2 the game's
/// switches (1 campaign, 4 local client, 8 hook and use swapped, 16
/// second attack busy, 32 extra recoil, 64 notifications), the map's
/// bounds, the IP-to-country path and `to`'s slot; 4 the fog (with
/// `sv_foginterval`, otherwise empty); 8 the vote commands; 16 the game
/// menu (`game_menu_send`); 32 the number of teams and which are allowed
/// (1 to 8, from `team_teams_allowed`); 64 the projectiles
/// (`projectile_info_send`); 128 the map's description and the welcome
/// text (the version, the profile and the MOTD, `\n` read as new lines;
/// the campaign's own message instead); 256 the armor's protection and
/// the stable health; 512 whether RocketMinsta runs, and then its host
/// name, MOTD, profile, version and buffs.
pub(super) const CLIENT_INIT_SEND: Rule = Rule {
    function: "client_init_send",
    cvar: "sv_rust_send",
    code: 0x638ab83f86ca94bd,
    parms: &[1, 1],
    returns: 1,
    fields: &["netaddress"],
    globals: &[
        "self",
        "MSG_ENTITY",
        "g_campaign",
        "g_buttons_hookuse_swap",
        "client_button_atck2_busy",
        "g_recoil_extra",
        "sv_notification_type",
        "world_min",
        "world_max",
        "sv_ip2country_subpath",
        "sv_foginterval",
        "client_fog",
        "team_teams",
        "team1",
        "team2",
        "team3",
        "team4",
        "map_description",
        "rm_active",
        "campaign_message",
        "g_balance_armor_blockpercent",
        "player_start_health",
        "g_balance_armor_rotstable",
        "g_buffs_enabled",
    ],
    calls: &[
        "vm_WriteByte",
        "vm_WriteChar",
        "vm_WriteShort",
        "vm_WriteCoord",
        "vm_WriteAngle",
        "vm_WriteString",
        "weapon_info_send",
        "vm_num_for_edict",
        "cvar_string",
        "game_menu_send",
        "team_teams_allowed",
        "projectile_info_send",
        "vm_strcat",
        "vm_strreplace",
    ],
    strings: &[
        "local",
        "sv_vote_commands",
        "^xF90RocketMinsta rexuiz-",
        "rexuizversion",
        "^7",
        "g_profile",
        "\n^8g_profile ^3",
        "^8",
        "sv_motd",
        "\n\n^8MOTD:\n^7",
        "\\n",
        "\n",
        "RocketMinsta rexuiz-",
        "This is ^1Rexuiz^7 ",
        "hostname",
        "",
    ],
    run: RuleRun::Acts(|env, a| {
        const G_CAMPAIGN: usize = 2;
        const G_WORLD_MIN: usize = 7;
        const G_WORLD_MAX: usize = 8;
        const G_IP2COUNTRY: usize = 9;
        const G_FOGINTERVAL: usize = 10;
        const G_FOG: usize = 11;
        const G_TEAM_TEAMS: usize = 12;
        const G_TEAM1: usize = 13;
        const G_DESCRIPTION: usize = 17;
        const G_RM_ACTIVE: usize = 18;
        const G_CAMPAIGN_MESSAGE: usize = 19;
        const G_BLOCKPERCENT: usize = 20;
        const G_START_HEALTH: usize = 21;
        const G_ROTSTABLE: usize = 22;
        const G_BUFFS: usize = 23;
        const F_WEAPON_INFO: usize = 6;
        const F_NUM_FOR_EDICT: usize = 7;
        const F_CVAR_STRING: usize = 8;
        const F_GAME_MENU: usize = 9;
        const F_TEAMS_ALLOWED: usize = 10;
        const F_PROJECTILE_INFO: usize = 11;
        const F_STRCAT: usize = 12;
        const F_STRREPLACE: usize = 13;
        const S_VOTE_COMMANDS: usize = 1;
        const S_RM_VERSION: usize = 2;
        const S_VERSION: usize = 3;
        const S_WHITE: usize = 4;
        const S_PROFILE: usize = 5;
        const S_PROFILE_HEAD: usize = 6;
        const S_PROFILE_TAIL: usize = 7;
        const S_MOTD: usize = 8;
        const S_MOTD_HEAD: usize = 9;
        const S_ESCAPED_NEWLINE: usize = 10;
        const S_NEWLINE: usize = 11;
        const S_RM_NAME: usize = 12;
        const S_THIS_IS: usize = 13;
        const S_HOSTNAME: usize = 14;
        const S_EMPTY: usize = 15;
        let (to, sf) = (a[0][0], f32::from_bits(a[1][0]));
        let has = |bit: i32| bitand(sf, bit) != 0.0;
        let cvar_string = |env: &mut RuleEnv, k: usize| -> anyhow::Result<[u32; 3]> {
            let name = env.string(k);
            env.call(F_CVAR_STRING, &[name])
        };
        // `strreplace("\\n", "\n", cvar_string("sv_motd"))`.
        let motd = |env: &mut RuleEnv| -> anyhow::Result<[u32; 3]> {
            let text = cvar_string(env, S_MOTD)?;
            let (from, into) = (env.string(S_ESCAPED_NEWLINE), env.string(S_NEWLINE));
            env.call(F_STRREPLACE, &[from, into, text])
        };
        write(env, WRITE_BYTE, 12f32.to_bits())?;
        write(env, WRITE_SHORT, a[1][0])?;
        if has(1) {
            env.call(F_WEAPON_INFO, &[])?;
        }
        if has(2) {
            let mut t = 0.0;
            if env.global_true(G_CAMPAIGN) {
                t = bitor(t, 1);
            }
            if env.field_is(to, 0, b"local")? {
                t = bitor(t, 4);
            }
            for (g, bit) in [(3, 8), (4, 16), (5, 32), (6, 64)] {
                if env.global_true(g) {
                    t = bitor(t, bit);
                }
            }
            write(env, WRITE_BYTE, t.to_bits())?;
            for g in [G_WORLD_MIN, G_WORLD_MAX] {
                for v in env.global_vec(g) {
                    write(env, WRITE_COORD, v.to_bits())?;
                }
            }
            write(env, WRITE_STRING, env.global(G_IP2COUNTRY))?;
            let number = f32::from_bits(env.call(F_NUM_FOR_EDICT, &[[to, 0, 0]])?[0]);
            write(env, WRITE_SHORT, (number - 1.0).to_bits())?;
        }
        if has(4) {
            let fog = if env.global_true(G_FOGINTERVAL) && !env.vm.string(env.global(G_FOG) as i32).is_empty() { env.global(G_FOG) } else { env.string(S_EMPTY)[0] };
            write(env, WRITE_STRING, fog)?;
        }
        if has(8) {
            let commands = cvar_string(env, S_VOTE_COMMANDS)?;
            write(env, WRITE_STRING, commands[0])?;
        }
        if has(16) {
            env.call(F_GAME_MENU, &[])?;
        }
        if has(32) {
            write(env, WRITE_BYTE, env.global(G_TEAM_TEAMS))?;
            let mut t = 0.0;
            if env.global_true(G_TEAM_TEAMS) {
                let me = env.global(0);
                env.call(F_TEAMS_ALLOWED, &[[me, 0, 0]])?;
                for (k, bit) in [1, 2, 4, 8].into_iter().enumerate() {
                    if env.global_float(G_TEAM1 + k) >= 0.0 {
                        t = bitor(t, bit);
                    }
                }
            }
            write(env, WRITE_BYTE, t.to_bits())?;
        }
        if has(64) {
            env.call(F_PROJECTILE_INFO, &[])?;
        }
        if has(128) {
            write(env, WRITE_STRING, env.global(G_DESCRIPTION))?;
            let version = cvar_string(env, S_VERSION)?;
            let mut s = if env.global_true(G_RM_ACTIVE) {
                let (head, tail) = (env.string(S_RM_VERSION), env.string(S_WHITE));
                env.call(F_STRCAT, &[head, version, tail])?
            } else {
                let head = env.string(S_THIS_IS);
                env.call(F_STRCAT, &[head, version])?
            };
            let profile = cvar_string(env, S_PROFILE)?;
            if !env.vm.string(profile[0] as i32).is_empty() {
                let (head, tail) = (env.string(S_PROFILE_HEAD), env.string(S_PROFILE_TAIL));
                s = env.call(F_STRCAT, &[s, head, profile, tail])?;
            }
            if env.global_true(G_CAMPAIGN) {
                s = [env.global(G_CAMPAIGN_MESSAGE), 0, 0];
            } else {
                let text = cvar_string(env, S_MOTD)?;
                if !env.vm.string(text[0] as i32).is_empty() {
                    let message = motd(env)?;
                    let head = env.string(S_MOTD_HEAD);
                    s = env.call(F_STRCAT, &[s, head, message])?;
                }
            }
            write(env, WRITE_STRING, s[0])?;
        }
        if has(256) {
            write(env, WRITE_COORD, env.global(G_BLOCKPERCENT))?;
            write(env, WRITE_COORD, (env.global_float(G_START_HEALTH) + env.global_float(G_ROTSTABLE)).to_bits())?;
        }
        if has(512) {
            write(env, WRITE_BYTE, env.global(G_RM_ACTIVE))?;
            if env.global_true(G_RM_ACTIVE) {
                let host = cvar_string(env, S_HOSTNAME)?;
                write(env, WRITE_STRING, host[0])?;
                let message = motd(env)?;
                write(env, WRITE_STRING, message[0])?;
                let profile = cvar_string(env, S_PROFILE)?;
                write(env, WRITE_STRING, profile[0])?;
                let version = cvar_string(env, S_VERSION)?;
                let head = env.string(S_RM_NAME);
                let name = env.call(F_STRCAT, &[head, version])?;
                write(env, WRITE_STRING, name[0])?;
                write(env, WRITE_COORD, env.global(G_BUFFS))?;
            }
        }
        Ok(Some(arg(1.0)))
    }),
};
