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
