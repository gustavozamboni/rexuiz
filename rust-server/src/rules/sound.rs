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

/// The player sample fields in `PLAYER_SOUND_ALL` order, then those in
/// `PLAYER_SOUND_VOICE_ALL` (`server/player/sound.qh`): a sample's field
/// is `playersound_` and its name.
const PLAYER_SOUND_FIELDS: &[&str] = &[
    "playersound_death",
    "playersound_drown",
    "playersound_gasp",
    "playersound_jump",
    "playersound_pain25",
    "playersound_pain50",
    "playersound_pain75",
    "playersound_pain100",
    "playersound_attack",
    "playersound_attackinfive",
    "playersound_meet",
    "playersound_seenflag",
    "playersound_taunt",
    "playersound_needhelp",
    "playersound_teamshoot",
];
/// How many of `PLAYER_SOUND_FIELDS` are not voice messages.
const PLAYER_SOUNDS: usize = 8;
/// `playersound_taunt` in `PLAYER_SOUND_FIELDS`: the field answered for
/// an unknown name.
const TAUNT: usize = 12;

/// `player_sound_sample_field` and `player_voice_message_sample_field`:
/// the field of the sample named `wanted` among fields `first..last` of
/// `PLAYER_SOUND_FIELDS`, the first match winning; else
/// `playersound_taunt` with `player_voice_message_sample_not_found` (the
/// rule's global 0) set. Both flags (globals 0 and 1) are cleared first.
fn sample_field(env: &mut RuleEnv, wanted: u32, first: usize, last: usize) -> anyhow::Result<Option<[u32; 3]>> {
    env.set_global_float(0, 0.0);
    env.set_global_float(1, 0.0);
    for (k, name) in PLAYER_SOUND_FIELDS.iter().enumerate().take(last).skip(first) {
        if env.vm.string(wanted as i32) == &name.as_bytes()["playersound_".len()..] {
            return Ok(Some([env.field_ofs(k), 0, 0]));
        }
    }
    env.set_global_float(0, 1.0);
    Ok(Some([env.field_ofs(TAUNT), 0, 0]))
}

/// `player_sound_sample_field` (`server/player/sound.qc`): the field of
/// the player sound named `type` (death, drown, gasp, jump, pain25 to
/// pain100); `playersound_taunt` and the not-found flag otherwise.
/// Switched by `sv_rust_sound`.
pub(super) const PLAYER_SOUND_SAMPLE_FIELD: Rule = Rule {
    function: "player_sound_sample_field",
    cvar: "sv_rust_sound",
    code: 0x3a7463679466f244,
    parms: &[1],
    returns: 1,
    fields: PLAYER_SOUND_FIELDS,
    globals: &["player_voice_message_sample_not_found", "player_voice_message_sample_fixed"],
    calls: &[],
    strings: &[],
    run: RuleRun::Acts(|env, args| sample_field(env, args[0][0], 0, PLAYER_SOUNDS)),
};

/// `player_voice_message_sample_field` (`server/player/sound.qc`): the
/// field of the voice message named `type` (attack, attackinfive, meet,
/// seenflag, taunt, needhelp, teamshoot); `playersound_taunt` and the
/// not-found flag otherwise. Switched by `sv_rust_sound`.
pub(super) const PLAYER_VOICE_MESSAGE_SAMPLE_FIELD: Rule = Rule {
    function: "player_voice_message_sample_field",
    cvar: "sv_rust_sound",
    code: 0x16d441778804551e,
    parms: &[1],
    returns: 1,
    fields: PLAYER_SOUND_FIELDS,
    globals: &["player_voice_message_sample_not_found", "player_voice_message_sample_fixed"],
    calls: &[],
    strings: &[],
    run: RuleRun::Acts(|env, args| sample_field(env, args[0][0], PLAYER_SOUNDS, PLAYER_SOUND_FIELDS.len())),
};

/// `player_sound_clear` (`server/player/sound.qc`): each sample of
/// `self` that is set freed (`str_unzone_ifneeded`) and emptied, in
/// `PLAYER_SOUND_FIELDS` order. Switched by `sv_rust_sound`.
pub(super) const PLAYER_SOUND_CLEAR: Rule = Rule {
    function: "player_sound_clear",
    cvar: "sv_rust_sound",
    code: 0xc0073f1b30cb8ca7,
    parms: &[],
    returns: 0,
    fields: PLAYER_SOUND_FIELDS,
    globals: &["self"],
    calls: &["str_unzone_ifneeded"],
    strings: &[],
    run: RuleRun::Acts(|env, _| {
        let me = env.global(0);
        for k in 0..PLAYER_SOUND_FIELDS.len() {
            if env.field_true(me, k)? {
                let s = env.field(me, k)?;
                env.call(0, &[[s, 0, 0]])?;
                env.set_field(me, k, 0)?;
            }
        }
        Ok(Some([env.vm.globals[0]; 3]))
    }),
};

/// `player_sound_copy` (`server/player/sound.qc`): each sample of `to`
/// freed (`str_unzone_ifneeded`) and replaced by a kept copy
/// (`str_zone_ifneeded`) of `from`'s, in `PLAYER_SOUND_FIELDS` order.
/// Switched by `sv_rust_sound`.
pub(super) const PLAYER_SOUND_COPY: Rule = Rule {
    function: "player_sound_copy",
    cvar: "sv_rust_sound",
    code: 0x925c619ef4e0c1b4,
    parms: &[1, 1],
    returns: 0,
    fields: PLAYER_SOUND_FIELDS,
    globals: &[],
    calls: &["str_unzone_ifneeded", "str_zone_ifneeded"],
    strings: &[],
    run: RuleRun::Acts(|env, args| {
        let (to, from) = (args[0][0], args[1][0]);
        for k in 0..PLAYER_SOUND_FIELDS.len() {
            let old = env.field(to, k)?;
            env.call(0, &[[old, 0, 0]])?;
            let s = env.field(from, k)?;
            let kept = env.call(1, &[[s, 0, 0]])?[0];
            env.set_field(to, k, kept)?;
        }
        Ok(Some([env.vm.globals[0]; 3]))
    }),
};

/// `player_sound_update` (`server/player/sound.qc`): `self`'s samples
/// cleared, then loaded from `sound/player/default.sounds` (which may
/// set the fixed ones), then from the body model's `.sounds` and
/// `_<skinindex>.sounds` files, later lines overriding; `_0.sounds` is
/// tried when neither of those two exists. Switched by `sv_rust_sound`.
pub(super) const PLAYER_SOUND_UPDATE: Rule = Rule {
    function: "player_sound_update",
    cvar: "sv_rust_sound",
    code: 0x1b7eae42d58d5168,
    parms: &[],
    returns: 0,
    fields: &["body", "model", "skinindex"],
    globals: &["self"],
    calls: &["player_sound_clear", "player_sound_load", "vm_strcat", "vm_ftos"],
    strings: &["sound/player/default.sounds", ".sounds", "_", "_0.sounds"],
    run: RuleRun::Acts(|env, _| {
        const BODY: usize = 0;
        const MODEL: usize = 1;
        const SKININDEX: usize = 2;
        const F_CLEAR: usize = 0;
        const F_LOAD: usize = 1;
        const F_STRCAT: usize = 2;
        const F_FTOS: usize = 3;
        let me = env.global(0);
        env.call(F_CLEAR, &[])?;
        let default = env.string(0);
        env.call(F_LOAD, &[default, arg(1.0)])?;
        let mut loaded = false;
        let body = env.field(me, BODY)?;
        let model = [env.field(body, MODEL)?, 0, 0];
        let ext = env.string(1);
        let f = env.call(F_STRCAT, &[model, ext])?;
        if crate::vm::Vm::truth(env.call(F_LOAD, &[f, arg(0.0)])?[0]) {
            loaded = true;
        }
        let body = env.field(me, BODY)?;
        let model = [env.field(body, MODEL)?, 0, 0];
        let skin = env.call(F_FTOS, &[arg(env.field_float(me, SKININDEX)?)])?;
        let (sep, ext) = (env.string(2), env.string(1));
        let f = env.call(F_STRCAT, &[model, sep, skin, ext])?;
        if crate::vm::Vm::truth(env.call(F_LOAD, &[f, arg(0.0)])?[0]) {
            loaded = true;
        }
        if !loaded {
            let body = env.field(me, BODY)?;
            let model = [env.field(body, MODEL)?, 0, 0];
            let ext = env.string(3);
            let f = env.call(F_STRCAT, &[model, ext])?;
            env.call(F_LOAD, &[f, arg(0.0)])?;
        }
        Ok(Some([env.vm.globals[0]; 3]))
    }),
};

/// `player_sound_voice_message` (`server/player/sound.qc`): player
/// `self` says voice message `type` (and `msg` in the chat, to its team
/// unless a taunt or "teamshot", as the QuakeC spells it). An unknown
/// type answers the list of known ones; the flood control
/// (`g_voice_flood_spv_team` or `g_voice_flood_spv` seconds per message,
/// none while paused) silences the sample but not the chat. A taunt
/// plays the taunt animation (on the gun when it has one) and, with
/// `sv_taunt`, is heard by each real client: from the player itself, or
/// its body's body when directional and not its own, attenuated as that
/// client asks (between `ATTN_MIN` and `ATTN_MAX`). "teamshoot" is heard
/// by the teammate that pushed the player last and by the player; other
/// messages by the team (everyone without teams). Clients with a
/// negative `cl_voice_directional` hear none. Switched by `sv_rust_sound`.
pub(super) const PLAYER_SOUND_VOICE_MESSAGE: Rule = Rule {
    function: "player_sound_voice_message",
    cvar: "sv_rust_sound",
    code: 0xbb7dae47c3d7f3ca,
    parms: &[1, 1],
    returns: 0,
    fields: &[
        "flags",
        "classname",
        "body",
        "weaponentity",
        "anim_taunt",
        "deadflag",
        "cvar_cl_voice_directional",
        "cvar_cl_voice_directional_taunt_attenuation",
        "pusher",
        "team",
        "floodcontrol_voiceteam",
        "floodcontrol_voice",
    ],
    globals: &[
        "msg_entity",
        "client_max_count",
        "self",
        "player_voice_message_sample_not_found",
        "player_sound_voice_samples_all",
        "g_voice_flood_spv_team",
        "g_voice_flood_spv",
        "time",
        "timeout_status",
        "sv_taunt",
        "team_teams",
    ],
    calls: &[
        "nextent",
        "vm_num_for_edict",
        "clienttype",
        "player_voice_message_sample_field",
        "vm_strcat",
        "vm_sprint",
        "chat_say",
        "sound_random_by_str",
        "anim_set",
        "sound_to",
    ],
    strings: &["Invalid voice. Use one of: ", "\n"],
    run: RuleRun::Acts(player_sound_voice_message),
};

fn player_sound_voice_message(env: &mut RuleEnv, args: &[[u32; 3]]) -> anyhow::Result<Option<[u32; 3]>> {
    const CLASSNAME: usize = 1;
    const BODY: usize = 2;
    const WEAPONENTITY: usize = 3;
    const ANIM_TAUNT: usize = 4;
    const DEADFLAG: usize = 5;
    const DIRECTIONAL: usize = 6;
    const TAUNT_ATTENUATION: usize = 7;
    const PUSHER: usize = 8;
    const TEAM: usize = 9;
    const FLOOD_TEAM: usize = 10;
    const FLOOD: usize = 11;
    const G_MSG: usize = 0;
    const G_SELF: usize = 2;
    const G_NOT_FOUND: usize = 3;
    const G_ALL: usize = 4;
    const G_SPV_TEAM: usize = 5;
    const G_SPV: usize = 6;
    const G_TIME: usize = 7;
    const G_TIMEOUT: usize = 8;
    const G_TAUNT: usize = 9;
    const G_TEAMS: usize = 10;
    const F_TYPE: usize = 2;
    const F_FIELD: usize = 3;
    const F_STRCAT: usize = 4;
    const F_SPRINT: usize = 5;
    const F_SAY: usize = 6;
    const F_RANDOM: usize = 7;
    const F_ANIM: usize = 8;
    const F_SOUND_TO: usize = 9;
    /// `CHAN_VOICE`, `VOL_BASEVOICE`, `ATTN_MIN`, `ATTN_MAX`,
    /// `CLIENTTYPE_REAL`, `DEAD_NO`.
    const CHAN_VOICE: f32 = 2.0;
    const VOL_BASEVOICE: f32 = 1.0;
    const ATTN_MIN: f32 = 0.015625;
    const ATTN_MAX: f32 = 3.984375;
    const CLIENTTYPE_REAL: f32 = 1.0;
    const DEAD_NO: f32 = 0.0;
    let (kind, msg) = (args[0], args[1]);
    let me = env.global(G_SELF);
    if !env.field_is(me, CLASSNAME, b"player")? {
        return Ok(Some([env.vm.globals[0]; 3]));
    }
    let sample = env.call(F_FIELD, &[kind])?[0];
    if env.global_true(G_NOT_FOUND) {
        let (a, b) = (env.string(0), env.string(1));
        let all = [env.global(G_ALL), 0, 0];
        let text = env.call(F_STRCAT, &[a, all, b])?;
        env.call(F_SPRINT, &[ent(me), text])?;
        return Ok(Some([env.vm.globals[0]; 3]));
    }
    let name = env.vm.string(kind[0] as i32).to_vec();
    let ownteam = name != b"taunt" && name != b"teamshot";
    let (spv, flood_field) = if ownteam {
        (env.global_float(G_SPV_TEAM), FLOOD_TEAM)
    } else {
        (env.global_float(G_SPV), FLOOD)
    };
    let time = env.global_float(G_TIME);
    let mut flood = false;
    let until = env.field_float(me, flood_field)?;
    if time >= until {
        env.set_field_float(me, flood_field, rexuiz_game::quakec::max(&[time, until]) + spv)?;
    } else {
        flood = true;
    }
    if env.global_float(G_TIMEOUT) == 2.0 {
        env.set_field_float(me, flood_field, 0.0)?;
        flood = false;
    }
    if !env.vm.string(msg[0] as i32).is_empty() {
        env.call(F_SAY, &[ent(me), arg(if ownteam { 1.0 } else { 0.0 }), ent(0), msg, arg(0.0)])?;
    }
    if flood {
        return Ok(Some([env.vm.globals[0]; 3]));
    }
    let chosen = env.field_by_ofs(me, sample)?.unwrap_or(0);
    let s = env.call(F_RANDOM, &[[chosen, 0, 0]])?;
    let sound_to = |env: &mut RuleEnv, from: u32, vol: f32, atten: f32| {
        env.call(F_SOUND_TO, &[arg(MSG_ONE), ent(from), arg(CHAN_VOICE), s, arg(vol), arg(atten)]).map(|_| ())
    };
    let real = |env: &mut RuleEnv, e: u32| -> anyhow::Result<bool> {
        Ok(f32::from_bits(env.call(F_TYPE, &[ent(e)])?[0]) == CLIENTTYPE_REAL)
    };
    if name == b"taunt" {
        if env.field_is(me, CLASSNAME, b"player")? && env.field_float(me, DEADFLAG)? == DEAD_NO {
            let body = env.field(me, BODY)?;
            let gun = env.field(body, WEAPONENTITY)?;
            let who = if gun != 0 { gun } else { env.field(me, BODY)? };
            let anim = env.field_vector(me, ANIM_TAUNT)?;
            env.call(F_ANIM, &[ent(who), anim, arg(0.0), arg(1.0), arg(1.0)])?;
        }
        if !env.global_true(G_TAUNT) {
            return Ok(Some([env.vm.globals[0]; 3]));
        }
        for_each_real_client(env, |env, m| {
            let directional = env.field_float(m, DIRECTIONAL)?;
            if directional >= 1.0 {
                let from = if m == me || env.field(me, BODY)? == 0 {
                    me
                } else {
                    let body = env.field(me, BODY)?;
                    env.field(body, BODY)?
                };
                let atten = env.field_float(m, TAUNT_ATTENUATION)?;
                let atten = rexuiz_game::quakec::bound(ATTN_MIN, atten, ATTN_MAX);
                sound_to(env, from, VOL_BASEVOICE, atten)?;
            } else if directional >= 0.0 {
                sound_to(env, me, VOL_BASEVOICE, ATTN_NONE)?;
            }
            Ok(())
        })?;
    } else if name == b"teamshoot" {
        let pusher = env.field(me, PUSHER)?;
        if pusher != 0 && env.field_float(pusher, TEAM)? == env.field_float(me, TEAM)? {
            env.set_global(G_MSG, pusher);
            if real(env, pusher)? {
                let directional = env.field_float(pusher, DIRECTIONAL)?;
                if directional == 1.0 {
                    sound_to(env, me, VOL_BASEVOICE, ATTN_MIN)?;
                } else if directional >= 0.0 {
                    sound_to(env, me, VOL_BASEVOICE, ATTN_NONE)?;
                }
            }
            env.set_global(G_MSG, me);
            if real(env, me)? {
                sound_to(env, me, VOL_BASE, ATTN_NONE)?;
            }
        }
    } else {
        for_each_real_client(env, |env, m| {
            if !env.global_true(G_TEAMS) || env.field_float(m, TEAM)? == env.field_float(me, TEAM)? {
                let directional = env.field_float(m, DIRECTIONAL)?;
                if directional == 1.0 {
                    sound_to(env, me, VOL_BASEVOICE, ATTN_MIN)?;
                } else if directional >= 0.0 {
                    sound_to(env, me, VOL_BASEVOICE, ATTN_NONE)?;
                }
            }
            Ok(())
        })?;
    }
    Ok(Some([env.vm.globals[0]; 3]))
}

/// `string(string s) sound_random_by_str` (`server/sound.qc`): one of a
/// numbered set of sounds named as "<base> <count>" (`sound_random` of
/// its first word and the number after it).
pub(super) const SOUND_RANDOM_BY_STR: Rule = Rule {
    function: "sound_random_by_str",
    cvar: "sv_rust_sound",
    code: 0x0eb186dcb04e8a6d,
    parms: &[1],
    returns: 1,
    fields: &[],
    globals: &[],
    calls: &["str_car", "str_cdr", "vm_stof", "sound_random"],
    strings: &[],
    run: RuleRun::Acts(|env, a| {
        let base = env.call(0, &[a[0]])?;
        let rest = env.call(1, &[a[0]])?;
        let count = env.call(2, &[[rest[0], 0, 0]])?;
        Ok(Some([env.call(3, &[[base[0], 0, 0], [count[0], 0, 0]])?[0], 0, 0]))
    }),
};
