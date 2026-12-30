//! Messages to the clients (`server/print.qc`, `server/announce.qc`,
//! `server/notification.qc`, `server/chat.qc`, `server/cmd.qc`),
//! switched by `sv_rust_print`; the network and stats helpers
//! (`server/net.qc`, `server/stat.qc`) and the flood check, switched by
//! `sv_rust_common_helpers`; the chat bubble spawned, switched by
//! `sv_rust_chat_bubble`.

use super::common::next_real_client;
use super::{arg, ent};
use crate::vm::{Rule, RuleRun};
use rexuiz_game::quakec::{bitand, bitor};

/// A void rule's return: the QuakeC's `OFS_RETURN` left as it was.
macro_rules! void {
    ($env:expr) => {
        Ok(Some([$env.vm.globals[0]; 3]))
    };
}

/// `MSG_ONE`, `SVC_TEMPENTITY`: constants the program folds.
const MSG_ONE: f32 = 1.0;
const SVC_TEMPENTITY: f32 = 23.0;

/// `print_to(cl, type, s, arg1, arg2, arg3)` (`server/print.qc`): a
/// message of `type` (its low 4 bits) for client `cl`'s HUD, with as
/// many arguments as the last non-empty one needs (the count in the
/// type byte's high bits). Switched by `sv_rust_print`.
pub(super) const PRINT_TO: Rule = Rule {
    function: "print_to",
    cvar: "sv_rust_print",
    code: 0xdd4c45e77d8db043,
    parms: &[1, 1, 1, 1, 1, 1],
    returns: 0,
    fields: &[],
    globals: &["msg_entity"],
    calls: &["vm_WriteByte", "__builtin_lshift", "vm_WriteString"],
    strings: &[],
    run: RuleRun::Acts(|env, a| {
        /// `NET_TE_CSQC_PRINT`, a constant the program folds.
        const NET_TE_CSQC_PRINT: f32 = 133.0;
        env.set_global(0, a[0][0]);
        env.call(0, &[arg(MSG_ONE), arg(SVC_TEMPENTITY)])?;
        env.call(0, &[arg(MSG_ONE), arg(NET_TE_CSQC_PRINT)])?;
        let kind = bitand(f32::from_bits(a[1][0]), 15);
        let empty = |k: usize| env.vm.string(a[k][0] as i32).is_empty();
        let c: f32 = if !empty(5) {
            3.0
        } else if !empty(4) {
            2.0
        } else if !empty(3) {
            1.0
        } else {
            0.0
        };
        let shifted = f32::from_bits(env.call(1, &[arg(c), arg(4.0)])?[0]);
        env.call(0, &[arg(MSG_ONE), arg(bitor(kind, shifted as i32))])?;
        env.call(2, &[arg(MSG_ONE), a[2]])?;
        for k in 0..c as usize {
            env.call(2, &[arg(MSG_ONE), a[3 + k]])?;
        }
        void!(env)
    }),
};

/// `announce_force(player, msg, txt)` (`server/announce.qc`): the
/// announcer's sound `msg` and text `txt` (with `g_announcer_print`;
/// printed big on RM servers) for `player` if a real client playing,
/// and first for each real client watching it. It cannot announce again
/// for 0.8 s (`announcetime`). Switched by `sv_rust_print`.
pub(super) const ANNOUNCE_FORCE: Rule = Rule {
    function: "announce_force",
    cvar: "sv_rust_print",
    code: 0x93f2e3315ae7063a,
    parms: &[1, 1, 1],
    returns: 0,
    fields: &["classname", "flags", "clientcamera", "announcetime"],
    globals: &["client_max_count", "time", "g_announcer_print", "rm_active", "msg_entity"],
    calls: &["nextent", "vm_num_for_edict", "clienttype", "announce_force", "sound_play2", "rm_bigprint", "vm_WriteByte", "vm_WriteString"],
    strings: &["player", ""],
    run: RuleRun::Acts(|env, a| {
        const CLASSNAME: usize = 0;
        const FLAGS: usize = 1;
        const CLIENTCAMERA: usize = 2;
        const ANNOUNCETIME: usize = 3;
        const F_CLIENTTYPE: usize = 2;
        const F_SELF: usize = 3;
        const F_SOUND: usize = 4;
        const F_BIGPRINT: usize = 5;
        const F_WRITEBYTE: usize = 6;
        const F_WRITESTRING: usize = 7;
        /// `VM_CLIENTTYPE_REAL` and `NET_TE_CSQC_ANNOUNCE_PRINT`:
        /// constants the program folds.
        const REAL: f32 = 1.0;
        const NET_TE_CSQC_ANNOUNCE_PRINT: f32 = 116.0;
        let player = a[0][0];
        if env.field_is(player, CLASSNAME, b"player")? {
            let mut e = 0;
            loop {
                e = next_real_client(env, e, FLAGS, (0, 1, F_CLIENTTYPE), 0)?;
                if e == 0 {
                    break;
                }
                if env.field(e, CLIENTCAMERA)? == player && e != player {
                    env.call(F_SELF, &[ent(e), a[1], a[2]])?;
                }
            }
        }
        if f32::from_bits(env.call(F_CLIENTTYPE, &[ent(player)])?[0]) != REAL {
            return void!(env);
        }
        if env.field(player, CLIENTCAMERA)? != player {
            return void!(env);
        }
        env.set_field_float(player, ANNOUNCETIME, env.global_float(1) + 0.8)?;
        if !env.vm.string(a[1][0] as i32).is_empty() {
            env.call(F_SOUND, &[ent(player), a[1]])?;
        }
        if !env.vm.string(a[2][0] as i32).is_empty() && env.global_true(2) {
            if env.global_true(3) {
                env.call(F_BIGPRINT, &[ent(player), a[2], env.string(1), arg(2.0)])?;
            } else {
                env.set_global(4, player);
                env.call(F_WRITEBYTE, &[arg(MSG_ONE), arg(SVC_TEMPENTITY)])?;
                env.call(F_WRITEBYTE, &[arg(MSG_ONE), arg(NET_TE_CSQC_ANNOUNCE_PRINT)])?;
                env.call(F_WRITESTRING, &[arg(MSG_ONE), a[2]])?;
            }
        }
        void!(env)
    }),
};

/// `announce(player, msg, txt)` (`server/announce.qc`): `announce_force`
/// unless `player` was announced to in the last 0.8 s. Switched by
/// `sv_rust_print`.
pub(super) const ANNOUNCE: Rule = Rule {
    function: "announce",
    cvar: "sv_rust_print",
    code: 0xd12343c1bf7e81b6,
    parms: &[1, 1, 1],
    returns: 0,
    fields: &["announcetime"],
    globals: &["time"],
    calls: &["announce_force"],
    strings: &[],
    run: RuleRun::Acts(|env, a| {
        if env.global_float(0) > env.field_float(a[0][0], 0)? {
            env.call(0, &[a[0], a[1], a[2]])?;
        }
        void!(env)
    }),
};

/// `notification(e1, icontype, iconmessage, e2)`
/// (`server/notification.qc`): a kill-feed line for everyone: `e1`
/// (named, flag 64, when not a client; else its number), the icon type
/// and `e2`'s number, then the icon's message. Switched by
/// `sv_rust_print`.
pub(super) const NOTIFICATION: Rule = Rule {
    function: "notification",
    cvar: "sv_rust_print",
    code: 0xcac1ea1235a33531,
    parms: &[1, 1, 1, 1],
    returns: 0,
    fields: &["netname"],
    globals: &["MSG_BROADCAST"],
    calls: &["vm_WriteByte", "clienttype", "vm_WriteString", "vm_num_for_edict", "vm_WriteShort", "vm_WriteCoord"],
    strings: &[],
    run: RuleRun::Acts(|env, a| {
        /// `NET_TE_CSQC_NOTIFICATION` and `VM_CLIENTTYPE_NOTACLIENT`:
        /// constants the program folds.
        const NET_TE_CSQC_NOTIFICATION: f32 = 124.0;
        const NOTACLIENT: f32 = 3.0;
        let msg = [env.global(0), 0, 0];
        env.call(0, &[msg, arg(SVC_TEMPENTITY)])?;
        env.call(0, &[msg, arg(NET_TE_CSQC_NOTIFICATION)])?;
        let mut icontype = f32::from_bits(a[1][0]);
        icontype = if f32::from_bits(env.call(1, &[a[0]])?[0]) == NOTACLIENT { bitor(icontype, 64) } else { bitand(icontype, -65) };
        env.call(0, &[msg, arg(icontype)])?;
        if bitand(icontype, 64) != 0.0 {
            let name = env.field(a[0][0], 0)?;
            env.call(2, &[msg, [name, 0, 0]])?;
        } else {
            let n = env.call(3, &[a[0]])?;
            env.call(4, &[msg, [n[0], 0, 0]])?;
        }
        let n = env.call(3, &[a[3]])?;
        env.call(4, &[msg, [n[0], 0, 0]])?;
        env.call(5, &[msg, a[2]])?;
        void!(env)
    }),
};

/// `chat_print(s)` (`server/chat.qc`): `s` printed to everyone as chat,
/// then passed to the modes (`plugin_chain_PublicPlayerChat`, from the
/// world). Switched by `sv_rust_print`.
pub(super) const CHAT_PRINT: Rule = Rule {
    function: "chat_print",
    cvar: "sv_rust_print",
    code: 0x61c3c3cada2c3d1c,
    parms: &[1],
    returns: 0,
    fields: &[],
    globals: &[],
    calls: &["vm_strcat", "bprint", "plugin_chain_PublicPlayerChat"],
    strings: &["\u{1}"],
    run: RuleRun::Acts(|env, a| {
        let text = env.call(0, &[env.string(0), a[0]])?;
        env.call(1, &[[text[0], 0, 0]])?;
        env.call(2, &[ent(0), a[0]])?;
        void!(env)
    }),
};

/// `cmd_print_to(e, s)` (`server/cmd.qc`): a command's answer `s` to
/// client `e` (as chat), or to the server's console when from the
/// world. Switched by `sv_rust_print`.
pub(super) const CMD_PRINT_TO: Rule = Rule {
    function: "cmd_print_to",
    cvar: "sv_rust_print",
    code: 0x35b3bd405741979f,
    parms: &[1, 1],
    returns: 0,
    fields: &[],
    globals: &[],
    calls: &["vm_strcat", "vm_sprint", "print"],
    strings: &["\u{1}", "\n"],
    run: RuleRun::Acts(|env, a| {
        if a[0][0] != 0 {
            let text = env.call(0, &[env.string(0), a[1], env.string(1)])?;
            env.call(1, &[a[0], [text[0], 0, 0]])?;
        } else {
            env.call(2, &[a[1], env.string(1)])?;
        }
        void!(env)
    }),
};

/// `cmd_floodcheck` (`server/cmd.qc`): whether client `self` sent more
/// than 8 commands this frame (never during a timeout's countdown,
/// `timeout_status` 2). Switched by `sv_rust_common_helpers`.
pub(super) const CMD_FLOODCHECK: Rule = Rule {
    function: "cmd_floodcheck",
    cvar: "sv_rust_common_helpers",
    code: 0xab9457d1bb43afaf,
    parms: &[],
    returns: 1,
    fields: &["cmd_floodtime", "cmd_floodcount"],
    globals: &["timeout_status", "self", "time"],
    calls: &[],
    strings: &[],
    run: RuleRun::Acts(|env, _| {
        if env.global_float(0) != 2.0 {
            let me = env.global(1);
            if env.global_float(2) == env.field_float(me, 0)? {
                env.set_field_float(me, 1, env.field_float(me, 1)? + 1.0)?;
                if env.field_float(me, 1)? > 8.0 {
                    return Ok(Some(arg(1.0)));
                }
            } else {
                env.set_field_float(me, 0, env.global_float(2))?;
                env.set_field_float(me, 1, 1.0)?;
            }
        }
        Ok(Some(arg(0.0)))
    }),
};

/// `net_write_int24(dest, val)` (`server/net.qc`): `val` written as a
/// short (its 256ths, floored) then a byte (the rest). Switched by
/// `sv_rust_common_helpers`.
pub(super) const NET_WRITE_INT24: Rule = Rule {
    function: "net_write_int24",
    cvar: "sv_rust_common_helpers",
    code: 0x59e0329358e45bb2,
    parms: &[1, 1],
    returns: 0,
    fields: &[],
    globals: &[],
    calls: &["floor", "vm_WriteShort", "vm_WriteByte"],
    strings: &[],
    run: RuleRun::Acts(|env, a| {
        let val = f32::from_bits(a[1][0]);
        // The QuakeC's `val / 256`, compiled as a product.
        let v = f32::from_bits(env.call(0, &[arg(val * 0.00390625)])?[0]);
        env.call(1, &[a[0], arg(v)])?;
        env.call(2, &[a[0], arg(val - v * 256.0)])?;
        void!(env)
    }),
};

/// `net_write_color(t, v)` (`server/net.qc`): a colour's three parts
/// (0 to 1) written as bytes (0 to 255). Switched by
/// `sv_rust_common_helpers`.
pub(super) const NET_WRITE_COLOR: Rule = Rule {
    function: "net_write_color",
    cvar: "sv_rust_common_helpers",
    code: 0x5d45eaabd1c88f4c,
    parms: &[1, 3],
    returns: 0,
    fields: &[],
    globals: &[],
    calls: &["bound", "vm_WriteByte"],
    strings: &[],
    run: RuleRun::Acts(|env, a| {
        for i in 0..3 {
            let x = f32::from_bits(a[1][i]) * 255.0;
            let b = env.call(0, &[arg(0.0), arg(x), arg(255.0)])?;
            env.call(1, &[a[0], [b[0], 0, 0]])?;
        }
        void!(env)
    }),
};

/// `net_write_vector(t, v)` (`server/net.qc`): a vector written as three
/// coordinates. Switched by `sv_rust_common_helpers`.
pub(super) const NET_WRITE_VECTOR: Rule = Rule {
    function: "net_write_vector",
    cvar: "sv_rust_common_helpers",
    code: 0x36d38ac0ae4a3750,
    parms: &[1, 3],
    returns: 0,
    fields: &[],
    globals: &[],
    calls: &["vm_WriteCoord"],
    strings: &[],
    run: RuleRun::Acts(|env, a| {
        for i in 0..3 {
            env.call(0, &[a[0], [a[1][i], 0, 0]])?;
        }
        void!(env)
    }),
};

/// `net_ip_clean` (`server/net.qc`): the parsed address's four parts
/// (`net_ip_pref1` to `4`) cleared. Switched by
/// `sv_rust_common_helpers`.
pub(super) const NET_IP_CLEAN: Rule = Rule {
    function: "net_ip_clean",
    cvar: "sv_rust_common_helpers",
    code: 0xa941bc484b7c9624,
    parms: &[],
    returns: 0,
    fields: &[],
    globals: &["net_ip_pref1", "net_ip_pref2", "net_ip_pref3", "net_ip_pref4"],
    calls: &[],
    strings: &[],
    run: RuleRun::Acts(|env, _| {
        for k in 0..4 {
            env.set_global(k, 0);
        }
        void!(env)
    }),
};

/// `stat_player_index_by_id(id)` (`server/stat.qc`): the stats' index
/// of the player of id `id` (`player/<id>/index` in `stat_db`), -1 if
/// none. Switched by `sv_rust_common_helpers`.
pub(super) const STAT_PLAYER_INDEX_BY_ID: Rule = Rule {
    function: "stat_player_index_by_id",
    cvar: "sv_rust_common_helpers",
    code: 0x25bd171a8fc54a71,
    parms: &[1],
    returns: 1,
    fields: &[],
    globals: &["stat_db"],
    calls: &["vm_strcat", "db_get", "vm_stof"],
    strings: &["player/", "/index"],
    run: RuleRun::Acts(|env, a| {
        let key = env.call(0, &[env.string(0), a[0], env.string(1)])?;
        let s = env.call(1, &[[env.global(0), 0, 0], [key[0], 0, 0]])?[0];
        if !env.vm.string(s as i32).is_empty() {
            let n = env.call(2, &[[s, 0, 0]])?;
            return Ok(Some([n[0], 0, 0]));
        }
        Ok(Some(arg(-1.0)))
    }),
};

/// `stat_player_score(i)` (`server/stat.qc`): the stats' score of
/// player index `i` (`player/<i>/score` in `stat_db`), "-1" if none.
/// Switched by `sv_rust_common_helpers`.
pub(super) const STAT_PLAYER_SCORE: Rule = Rule {
    function: "stat_player_score",
    cvar: "sv_rust_common_helpers",
    code: 0xc42631ba380b5f17,
    parms: &[1],
    returns: 1,
    fields: &[],
    globals: &["stat_db"],
    calls: &["vm_ftos", "vm_strcat", "db_get"],
    strings: &["player/", "/score", "-1"],
    run: RuleRun::Acts(|env, a| {
        let n = env.call(0, &[a[0]])?;
        let key = env.call(1, &[env.string(0), [n[0], 0, 0], env.string(1)])?;
        let s = env.call(2, &[[env.global(0), 0, 0], [key[0], 0, 0]])?[0];
        if !env.vm.string(s as i32).is_empty() {
            return Ok(Some([s, 0, 0]));
        }
        Ok(Some(env.string(2)))
    }),
};

/// `chat_bubble_spawn` (`server/chat.qc`): player `self`'s chat bubble,
/// attached to its body, hidden until its first think
/// (`chat_bubble_think`, at once). Switched by `sv_rust_chat_bubble`.
pub(super) const CHAT_BUBBLE_SPAWN: Rule = Rule {
    function: "chat_bubble_spawn",
    cvar: "sv_rust_chat_bubble",
    code: 0x34688921b703f25f,
    parms: &[],
    returns: 0,
    fields: &["owner", "playerid", "body", "think", "nextthink", "effects"],
    globals: &["self", "time"],
    calls: &["spawn", "setattachment", "chat_bubble_think", "setmodel"],
    strings: &["", "models/misc/chatbubble.spr"],
    run: RuleRun::Acts(|env, _| {
        /// `VM_EF_LOWPRECISION | VM_EF_NODRAW`, a constant the program
        /// folds.
        const EFFECTS: f32 = 4194320.0;
        let e = env.call(0, &[])?[0];
        let me = env.global(0);
        env.set_field(e, 0, me)?;
        env.set_field(e, 1, env.field(me, 1)?)?;
        let body = env.field(env.global(0), 2)?;
        env.call(1, &[ent(e), ent(body), env.string(0)])?;
        env.set_field(e, 3, env.function(2))?;
        env.set_field_float(e, 4, env.global_float(1))?;
        env.set_field_float(e, 5, EFFECTS)?;
        env.call(3, &[ent(e), env.string(1)])?;
        void!(env)
    }),
};
