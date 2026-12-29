//! Sounds sent to clients (`server/sound.qc`): a sample played at a
//! point or on an entity, stopped, played to one player, a team or all,
//! a touch's sound kept from repeating, and a sample picked at random.
//! Switched by `sv_rust_sound`; the messages are the QuakeC's, byte for
//! byte.

use super::{arg, ent, float, vec3};
use crate::vm::{Rule, RuleEnv, RuleRun};
use rexuiz_game::quakec::{add, bitand, bitor, scale};

/// `SVC_SOUND`, `SVC_STOPSOUND`: the engine's message numbers.
const SVC_SOUND: f32 = 6.0;
const SVC_STOPSOUND: f32 = 16.0;
/// `SND_VOLUME`, `SND_ATTENUATION`, `SND_LARGEENTITY`, `SND_LARGESOUND`:
/// which parts the message carries.
const SND_VOLUME: f32 = 1.0;
const SND_ATTENUATION: f32 = 2.0;
const SND_LARGEENTITY: f32 = 8.0;
const SND_LARGESOUND: f32 = 16.0;
/// `MSG_BROADCAST`, `MSG_ONE`, `MSG_ALL`.
const MSG_BROADCAST: f32 = 0.0;
const MSG_ONE: f32 = 1.0;
const MSG_ALL: f32 = 2.0;
/// `CHAN_AUTO`, `VOL_BASE`, `ATTN_NONE`.
const CHAN_AUTO: f32 = 0.0;
const VOL_BASE: f32 = 0.7;
const ATTN_NONE: f32 = 0.0;

/// `sound_to_at`: sample `samp` heard from `o`, on channel `chan` of `e`,
/// sent to `dest`: the volume (0 to 1, sent in 255ths) and attenuation
/// (sent in 64ths) only when not full and normal; the entity number and
/// channel packed in a short below entity 8192, else apart; the sample's
/// number in a byte below 256, else a short. Switched by `sv_rust_sound`.
pub(super) const SOUND_TO_AT: Rule = Rule {
    function: "sound_to_at",
    cvar: "sv_rust_sound",
    code: 0x0bdab03aa8816685,
    parms: &[1, 1, 3, 1, 1, 1, 1],
    returns: 0,
    fields: &[],
    globals: &[],
    calls: &["vm_num_for_edict", "precache_sound_index", "floor", "vm_WriteByte", "vm_WriteShort", "vm_WriteCoord"],
    strings: &[],
    run: RuleRun::Acts(sound_to_at),
};

/// `void(float dest, entity e, vector o, float chan, string samp, float
/// vol, float atten)`.
fn sound_to_at(env: &mut RuleEnv, args: &[[u32; 3]]) -> anyhow::Result<Option<[u32; 3]>> {
    const F_NUM: usize = 0;
    const F_INDEX: usize = 1;
    const F_FLOOR: usize = 2;
    const F_BYTE: usize = 3;
    const F_SHORT: usize = 4;
    const F_COORD: usize = 5;
    let dest = args[0];
    let o = args[2].map(f32::from_bits);
    let chan = f32::from_bits(args[3][0]);
    let (vol, atten) = (f32::from_bits(args[5][0]), f32::from_bits(args[6][0]));
    let entno = f32::from_bits(env.call(F_NUM, &[args[1]])?[0]);
    let idx = f32::from_bits(env.call(F_INDEX, &[args[4]])?[0]);
    let atten = f32::from_bits(env.call(F_FLOOR, &[arg(atten * 64.0)])?[0]);
    let vol = f32::from_bits(env.call(F_FLOOR, &[arg(vol * 255.0)])?[0]);
    let mut flags = 0.0;
    if vol != 255.0 {
        flags = bitor(flags, SND_VOLUME as i32);
    }
    if atten != 64.0 {
        flags = bitor(flags, SND_ATTENUATION as i32);
    }
    if entno >= 8192.0 {
        flags = bitor(flags, SND_LARGEENTITY as i32);
    }
    if idx >= 256.0 {
        flags = bitor(flags, SND_LARGESOUND as i32);
    }
    env.call(F_BYTE, &[dest, arg(SVC_SOUND)])?;
    env.call(F_BYTE, &[dest, arg(flags)])?;
    if bitand(flags, SND_VOLUME as i32) != 0.0 {
        env.call(F_BYTE, &[dest, arg(vol)])?;
    }
    if bitand(flags, SND_ATTENUATION as i32) != 0.0 {
        env.call(F_BYTE, &[dest, arg(atten)])?;
    }
    if bitand(flags, SND_LARGEENTITY as i32) != 0.0 {
        env.call(F_SHORT, &[dest, arg(entno)])?;
        env.call(F_BYTE, &[dest, arg(chan)])?;
    } else {
        env.call(F_SHORT, &[dest, arg(entno * 8.0 + chan)])?;
    }
    if bitand(flags, SND_LARGESOUND as i32) != 0.0 {
        env.call(F_SHORT, &[dest, arg(idx)])?;
    } else {
        env.call(F_BYTE, &[dest, arg(idx)])?;
    }
    for c in o {
        env.call(F_COORD, &[dest, arg(c)])?;
    }
    Ok(Some([env.vm.globals[0]; 3]))
}

/// `sound_to`: `sound_to_at` from the middle of `e`'s box. Switched by
/// `sv_rust_sound`.
pub(super) const SOUND_TO: Rule = Rule {
    function: "sound_to",
    cvar: "sv_rust_sound",
    code: 0x496072d9ff26af19,
    parms: &[1, 1, 1, 1, 1, 1],
    returns: 0,
    fields: &["origin", "mins", "maxs"],
    globals: &[],
    calls: &["sound_to_at"],
    strings: &[],
    run: RuleRun::Acts(|env, args| {
        let e = args[1][0];
        let half = scale(add(env.field_vec(e, 1)?, env.field_vec(e, 2)?), 0.5);
        let o = add(env.field_vec(e, 0)?, half);
        env.call(0, &[args[0], args[1], vec3(o), args[2], args[3], args[4], args[5]])?;
        Ok(Some([env.vm.globals[0]; 3]))
    }),
};

/// `sound_at`: `sound_to_at` to all, unreliably (`MSG_BROADCAST`).
/// Switched by `sv_rust_sound`.
pub(super) const SOUND_AT: Rule = Rule {
    function: "sound_at",
    cvar: "sv_rust_sound",
    code: 0xbb5515d5efdee36a,
    parms: &[1, 3, 1, 1, 1, 1],
    returns: 0,
    fields: &[],
    globals: &[],
    calls: &["sound_to_at"],
    strings: &[],
    run: RuleRun::Acts(|env, args| {
        env.call(0, &[arg(MSG_BROADCAST), args[0], args[1], args[2], args[3], args[4], args[5]])?;
        Ok(Some([env.vm.globals[0]; 3]))
    }),
};

/// `sound_stop_to`: channel `chan` of `e` silenced for `dest`: a stop
/// message below entity 8192, else the null sample played over it at
/// `e`'s origin. Switched by `sv_rust_sound`.
pub(super) const SOUND_STOP_TO: Rule = Rule {
    function: "sound_stop_to",
    cvar: "sv_rust_sound",
    code: 0xa66117650b5950b0,
    parms: &[1, 1, 1],
    returns: 0,
    fields: &["origin"],
    globals: &[],
    calls: &["vm_num_for_edict", "precache_sound_index", "vm_WriteByte", "vm_WriteShort", "vm_WriteCoord"],
    strings: &["misc/null.wav"],
    run: RuleRun::Acts(sound_stop_to),
};

/// `void(float dest, entity e, float chan)`.
fn sound_stop_to(env: &mut RuleEnv, args: &[[u32; 3]]) -> anyhow::Result<Option<[u32; 3]>> {
    const F_NUM: usize = 0;
    const F_INDEX: usize = 1;
    const F_BYTE: usize = 2;
    const F_SHORT: usize = 3;
    const F_COORD: usize = 4;
    let (dest, e, chan) = (args[0], args[1][0], f32::from_bits(args[2][0]));
    let entno = f32::from_bits(env.call(F_NUM, &[ent(e)])?[0]);
    if entno >= 8192.0 {
        let null = env.string(0);
        let idx = f32::from_bits(env.call(F_INDEX, &[null])?[0]);
        let large = idx >= 256.0;
        let flags = if large { SND_LARGEENTITY + SND_LARGESOUND } else { SND_LARGEENTITY };
        env.call(F_BYTE, &[dest, arg(SVC_SOUND)])?;
        env.call(F_BYTE, &[dest, arg(flags)])?;
        env.call(F_SHORT, &[dest, arg(entno)])?;
        env.call(F_BYTE, &[dest, arg(chan)])?;
        env.call(if large { F_SHORT } else { F_BYTE }, &[dest, arg(idx)])?;
        // `e.origin` read again for each coordinate, as the QuakeC.
        for k in 0..3 {
            let c = env.field_vec(e, 0)?[k];
            env.call(F_COORD, &[dest, arg(c)])?;
        }
    } else {
        env.call(F_BYTE, &[dest, arg(SVC_STOPSOUND)])?;
        env.call(F_SHORT, &[dest, arg(entno * 8.0 + chan)])?;
    }
    Ok(Some([env.vm.globals[0]; 3]))
}

/// `sound_stop`: `sound_stop_to` unreliably, then reliably in case the
/// first is lost. Switched by `sv_rust_sound`.
pub(super) const SOUND_STOP: Rule = Rule {
    function: "sound_stop",
    cvar: "sv_rust_sound",
    code: 0x2d855850ab090a5d,
    parms: &[1, 1],
    returns: 0,
    fields: &[],
    globals: &[],
    calls: &["sound_stop_to"],
    strings: &[],
    run: RuleRun::Acts(|env, args| {
        env.call(0, &[arg(MSG_BROADCAST), args[0], args[1]])?;
        env.call(0, &[arg(MSG_ALL), args[0], args[1]])?;
        Ok(Some([env.vm.globals[0]; 3]))
    }),
};

/// `sound_play2`: `filename` played to player `e` only, without
/// attenuation. Switched by `sv_rust_sound`.
pub(super) const SOUND_PLAY2: Rule = Rule {
    function: "sound_play2",
    cvar: "sv_rust_sound",
    code: 0xe51ef1454c480084,
    parms: &[1, 1],
    returns: 0,
    fields: &[],
    globals: &["msg_entity"],
    calls: &["sound_to_at"],
    strings: &[],
    run: RuleRun::Acts(|env, args| {
        env.set_global(0, args[0][0]);
        env.call(0, &[arg(MSG_ONE), ent(0), vec3([0.0; 3]), arg(CHAN_AUTO), args[1], arg(VOL_BASE), arg(ATTN_NONE)])?;
        Ok(Some([env.vm.globals[0]; 3]))
    }),
};

/// `sound_spam`: `samp` played on `e` at most once per frame (its
/// `announcetime`); true when played. Switched by `sv_rust_sound`.
pub(super) const SOUND_SPAM: Rule = Rule {
    function: "sound_spam",
    cvar: "sv_rust_sound",
    code: 0x63aaed5d707737f9,
    parms: &[1, 1, 1, 1, 1],
    returns: 1,
    fields: &["announcetime"],
    globals: &["time"],
    calls: &["vm_sound"],
    strings: &[],
    run: RuleRun::Acts(|env, args| {
        let e = args[0][0];
        let time = env.global_float(0);
        if time > env.field_float(e, 0)? {
            env.set_field_float(e, 0, time)?;
            env.call(0, &[args[0], args[1], args[2], args[3], args[4]])?;
            return Ok(float(1.0));
        }
        Ok(float(0.0))
    }),
};

/// `sound_play2team`: `filename` played to each real player (a client,
/// not a bot, of class "player") of team `t`. Switched by
/// `sv_rust_sound`.
pub(super) const SOUND_PLAY2TEAM: Rule = Rule {
    function: "sound_play2team",
    cvar: "sv_rust_sound",
    code: 0x3bfaf9f3208fe3bd,
    parms: &[1, 1],
    returns: 0,
    fields: &["flags", "classname", "team"],
    globals: &["client_max_count"],
    calls: &["nextent", "vm_num_for_edict", "clienttype", "sound_play2"],
    strings: &[],
    run: RuleRun::Acts(sound_play2team),
};

/// `void(float t, string filename)`.
fn sound_play2team(env: &mut RuleEnv, args: &[[u32; 3]]) -> anyhow::Result<Option<[u32; 3]>> {
    const FLAGS: usize = 0;
    const CLASSNAME: usize = 1;
    const TEAM: usize = 2;
    const G_MAX: usize = 0;
    const F_NEXT: usize = 0;
    const F_NUM: usize = 1;
    const F_TYPE: usize = 2;
    const F_PLAY2: usize = 3;
    /// `FL_CLIENT`, `CLIENTTYPE_REAL`.
    const FL_CLIENT: i32 = 8;
    const CLIENTTYPE_REAL: f32 = 1.0;
    let t = f32::from_bits(args[0][0]);
    let mut head = 0;
    loop {
        head = env.call(F_NEXT, &[ent(head)])?[0];
        if head == 0 || f32::from_bits(env.call(F_NUM, &[ent(head)])?[0]) > env.global_float(G_MAX) {
            break;
        }
        if bitand(env.field_float(head, FLAGS)?, FL_CLIENT) == 0.0 {
            continue;
        }
        if f32::from_bits(env.call(F_TYPE, &[ent(head)])?[0]) != CLIENTTYPE_REAL {
            continue;
        }
        if env.field_is(head, CLASSNAME, b"player")? && env.field_float(head, TEAM)? == t {
            env.call(F_PLAY2, &[ent(head), args[1]])?;
        }
    }
    Ok(Some([env.vm.globals[0]; 3]))
}

/// `sound_play2all`: `samp` played by the world to all, without
/// attenuation. Switched by `sv_rust_sound`.
pub(super) const SOUND_PLAY2ALL: Rule = Rule {
    function: "sound_play2all",
    cvar: "sv_rust_sound",
    code: 0x58635d3459341797,
    parms: &[1],
    returns: 0,
    fields: &[],
    globals: &[],
    calls: &["vm_sound"],
    strings: &[],
    run: RuleRun::Acts(|env, args| {
        env.call(0, &[ent(0), arg(CHAN_AUTO), args[0], arg(VOL_BASE), arg(ATTN_NONE)])?;
        Ok(Some([env.vm.globals[0]; 3]))
    }),
};

/// `sound_random`: `s` followed by a number from 1 to `n` drawn at random
/// and ".wav"; `s` and ".wav" below 1; empty for an empty `s`. Switched
/// by `sv_rust_sound`.
pub(super) const SOUND_RANDOM: Rule = Rule {
    function: "sound_random",
    cvar: "sv_rust_sound",
    code: 0x86807dfb85a37cc2,
    parms: &[1, 1],
    returns: 1,
    fields: &[],
    globals: &[],
    calls: &["vm_strcat", "random", "floor", "vm_ftos"],
    strings: &["", ".wav"],
    run: RuleRun::Acts(sound_random),
};

/// `string(string s, float n)`.
fn sound_random(env: &mut RuleEnv, args: &[[u32; 3]]) -> anyhow::Result<Option<[u32; 3]>> {
    const F_STRCAT: usize = 0;
    const F_RANDOM: usize = 1;
    const F_FLOOR: usize = 2;
    const F_FTOS: usize = 3;
    const S_EMPTY: usize = 0;
    const S_WAV: usize = 1;
    let (s, n) = (args[0], f32::from_bits(args[1][0]));
    let empty = env.string(S_EMPTY);
    if env.vm.string(s[0] as i32).is_empty() {
        return Ok(Some([empty[0], 0, 0]));
    }
    let wav = env.string(S_WAV);
    if n < 1.0 {
        let r = env.call(F_STRCAT, &[s, wav])?;
        return Ok(Some([r[0], 0, 0]));
    }
    let x = f32::from_bits(env.call(F_RANDOM, &[])?[0]);
    let k = env.call(F_FLOOR, &[arg(x * n + 1.0)])?;
    let text = env.call(F_FTOS, &[k])?;
    let r = env.call(F_STRCAT, &[s, text, wav])?;
    Ok(Some([r[0], 0, 0]))
}

/// Each real client in turn as `msg_entity` (`CLIENT_FOR_EACH_REAL`),
/// `each` called for it; `msg_entity` left as the QuakeC's loop leaves
/// it (world, or the first entity past `client_max_count`). Calls
/// `F_NEXT` `nextent`, `F_NUM` `vm_num_for_edict` and `F_TYPE`
/// `clienttype`; globals `G_MSG` `msg_entity` and `G_MAX`
/// `client_max_count`; field `FLAGS` `flags`.
fn for_each_real_client(
    env: &mut RuleEnv,
    mut each: impl FnMut(&mut RuleEnv, u32) -> anyhow::Result<()>,
) -> anyhow::Result<()> {
    const FLAGS: usize = 0;
    const G_MSG: usize = 0;
    const G_MAX: usize = 1;
    const F_NEXT: usize = 0;
    const F_NUM: usize = 1;
    const F_TYPE: usize = 2;
    /// `FL_CLIENT`, `CLIENTTYPE_REAL`.
    const FL_CLIENT: i32 = 8;
    const CLIENTTYPE_REAL: f32 = 1.0;
    env.set_global(G_MSG, 0);
    loop {
        let m = env.global(G_MSG);
        let next = env.call(F_NEXT, &[ent(m)])?[0];
        env.set_global(G_MSG, next);
        if next == 0 || f32::from_bits(env.call(F_NUM, &[ent(next)])?[0]) > env.global_float(G_MAX) {
            return Ok(());
        }
        if bitand(env.field_float(next, FLAGS)?, FL_CLIENT) == 0.0 {
            continue;
        }
        if f32::from_bits(env.call(F_TYPE, &[ent(next)])?[0]) != CLIENTTYPE_REAL {
            continue;
        }
        each(env, next)?;
    }
}

/// `player_sound` (`server/player/sound.qc`): `s` played on channel
/// `chan` at player `e`'s origin to each real client: from `e` to `e`
/// and its spectators (`clientcamera`), from its body's body to the
/// others. Switched by `sv_rust_sound`.
pub(super) const PLAYER_SOUND: Rule = Rule {
    function: "player_sound",
    cvar: "sv_rust_sound",
    code: 0x3ac1f202c8352dae,
    parms: &[1, 1, 1, 1, 1],
    returns: 0,
    fields: &["flags", "clientcamera", "origin", "body"],
    globals: &["msg_entity", "client_max_count"],
    calls: &["nextent", "vm_num_for_edict", "clienttype", "sound_to_at"],
    strings: &[],
    run: RuleRun::Acts(|env, args| {
        const CLIENTCAMERA: usize = 1;
        const ORIGIN: usize = 2;
        const BODY: usize = 3;
        const F_TO_AT: usize = 3;
        let e = args[0][0];
        for_each_real_client(env, |env, m| {
            let from = if env.field(m, CLIENTCAMERA)? == e {
                e
            } else {
                let body = env.field(e, BODY)?;
                env.field(body, BODY)?
            };
            let o = env.field_vector(e, ORIGIN)?;
            env.call(F_TO_AT, &[arg(MSG_ONE), ent(from), o, args[1], args[2], args[3], args[4]])?;
            Ok(())
        })?;
        Ok(Some([env.vm.globals[0]; 3]))
    }),
};

/// `player_sound_stop` (`server/player/sound.qc`): channel `chan` of
/// player `e` silenced for each real client: on `e` for itself, on its
/// body's body for the others. Switched by `sv_rust_sound`.
pub(super) const PLAYER_SOUND_STOP: Rule = Rule {
    function: "player_sound_stop",
    cvar: "sv_rust_sound",
    code: 0x060d9721f7417c60,
    parms: &[1, 1],
    returns: 0,
    fields: &["flags", "body"],
    globals: &["msg_entity", "client_max_count"],
    calls: &["nextent", "vm_num_for_edict", "clienttype", "sound_stop_to"],
    strings: &[],
    run: RuleRun::Acts(|env, args| {
        const BODY: usize = 1;
        const F_STOP_TO: usize = 3;
        let e = args[0][0];
        for_each_real_client(env, |env, m| {
            let from = if m == e {
                e
            } else {
                let body = env.field(e, BODY)?;
                env.field(body, BODY)?
            };
            env.call(F_STOP_TO, &[arg(MSG_ONE), ent(from), args[1]])?;
            Ok(())
        })?;
        Ok(Some([env.vm.globals[0]; 3]))
    }),
};
