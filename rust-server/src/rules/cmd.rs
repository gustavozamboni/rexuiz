//! A client's commands (`server/cmd.qc`): `SV_ParseClientCommand`
//! (`cmd_client`), run by the engine for each command a client sends.
//! Switched by `sv_rust_client_cmd`.

use super::{arg, ent};
use crate::vm::{Rule, RuleEnv, RuleRun, Vm};
use rexuiz_game::quakec::{bitand, bitor};

// Fields.
const FLAGS: usize = 0;
const CLIENT_FLAGS: usize = 1;
const CLASSNAME: usize = 2;
const TEAM: usize = 3;
const READY: usize = 4;
const NETNAME: usize = 5;
const NEXTTHINK: usize = 6;
const ENEMY: usize = 7;
const THINK: usize = 8;
const ORIGIN: usize = 9;
const ABUSER: usize = 10;
const MUTED: usize = 11;
const DISCARDABLEDEMO: usize = 12;

// Globals.
const G_SELF: usize = 0;
const G_WORLD: usize = 1;
const G_TEAM_TEAMS: usize = 2;
const G_CAMPAIGN: usize = 3;
const G_TEAM_LOCK: usize = 4;
const G_COLOR_TEAM1: usize = 5;
const G_WARMUP_ACTIVE: usize = 9;
const G_RESTART_HAPPENED: usize = 10;
const G_TIMEOUT_STATUS: usize = 11;
const G_MAP_FINISHED: usize = 12;
const G_MSG_ENTITY: usize = 13;
const G_MSG_ONE: usize = 14;
const G_SVC_TEMPENTITY: usize = 15;
const G_RECORDS_REPLY: usize = 16;
const G_RECORDS_REPLY_EXTRA: usize = 17;
const G_TIME: usize = 18;
const G_TICRATE: usize = 19;
const G_FIRSTTOKEN: usize = 20;
const G_CVAR_CHANGES: usize = 21;

// Calls.
const F_PRECONNECT_ABORT: usize = 0;
const F_TOKENIZE: usize = 1;
const F_ARGV: usize = 2;
const F_FLOODCHECK: usize = 3;
const F_PLUGINS: usize = 4;
const F_VOTE_CMD: usize = 5;
const F_MAP_VOTE: usize = 6;
const F_STOF: usize = 7;
const F_STRCAT: usize = 8;
const F_SPRINT: usize = 9;
const F_START_INDEX: usize = 10;
const F_END_INDEX: usize = 11;
const F_SUBSTRING: usize = 12;
const F_DEFSTRING: usize = 13;
const F_CVARS_PARSE: usize = 14;
const F_TEAM_CHANGE_KILL: usize = 15;
const F_TO_PLAYER: usize = 16;
const F_TEAM_CHANGE: usize = 17;
const F_CVAR: usize = 18;
const F_READY_ALLOWED: usize = 19;
const F_PRINT_ALL: usize = 20;
const F_WARMUP_NOTE: usize = 21;
const F_READY_COUNT: usize = 22;
const F_MAPLIST: usize = 23;
const F_LSMAPS: usize = 24;
const F_WRITE_BYTE: usize = 25;
const F_LSMAPS2: usize = 26;
const F_WRITE_STRING: usize = 27;
const F_SPAWN: usize = 28;
const F_VOICE: usize = 29;
const F_CHAT_SAY: usize = 30;
const F_ENTITY_FROM_ARGV: usize = 31;
const F_MAGICEAR: usize = 32;
const F_SCORE_PRINT: usize = 33;
const F_MENU_SELECT: usize = 34;
const F_VTOS: usize = 35;
const F_FLOOR: usize = 36;
const F_RECORDS: usize = 37;
const F_PRINT: usize = 38;
const F_FORBIDDEN: usize = 39;
const F_MUTE: usize = 40;
const F_DECOLORIZE: usize = 41;
const F_STRLEN: usize = 42;
const F_CLIENTCOMMAND: usize = 43;
const F_RECORDS_THINK: usize = 44;

/// The strings of [`SV_PARSECLIENTCOMMAND`], by name.
const S_SENTCVAR: usize = 0;
const S_PAUSE: usize = 1;
const S_PRESPAWN: usize = 2;
const S_SPAWN: usize = 3;
const S_BEGIN: usize = 4;
const S_EMPTY: usize = 5;
const S_NEWLINE: usize = 6;
const S_QUOTE_OPEN: usize = 7;
const S_QUOTE: usize = 8;
const S_ON: usize = 10;
const S_OFF: usize = 11;
const S_AUTOSWITCH_TURNED: usize = 12;
const S_SELECTTEAM_TEAMGAMES: usize = 13;
const S_SELECTTEAM_BEGUN: usize = 14;
const S_SELECTTEAM_USAGE: usize = 19;
const S_NOT_RECOGNISED: usize = 20;
const S_READY_RESTART: usize = 21;
const S_READY_REPEATABLE: usize = 22;
const S_NOT_READY: usize = 23;
const S_IS_READY: usize = 24;
const S_RESTARTED: usize = 25;
const S_NO_RECORDS: usize = 26;
const S_RECORDS: usize = 27;
const S_TELL_USAGE: usize = 28;
const S_YOUR_LOCATION: usize = 29;
const S_INVALID: usize = 30;
const S_COLON: usize = 31;
const S_EMPTY_NAME: usize = 32;
const S_NAME_CMD: usize = 33;
const S_TILDE: usize = 34;

/// The commands the dispatcher handles itself, in its order of tests.
const COMMANDS: [&[u8]; 21] = [
    b"autoswitch",
    b"sentcvar",
    b"spectate",
    b"join",
    b"selectteam",
    b"ready",
    b"maplist",
    b"lsmaps",
    b"lsmaps2",
    b"records",
    b"voice",
    b"say",
    b"say_team",
    b"tell",
    b"teamstatus",
    b"cvar_changes",
    b"menu_select",
    b"mylocation",
    b"recordlistchunk",
    b"name",
    b"",
];

/// The engine's own commands, passed on to it (`clientcommand`); any
/// other is refused with a warning.
const ENGINE_COMMANDS: [&[u8]; 27] = [
    b"status",
    b"max",
    b"monster",
    b"scrag",
    b"wraith",
    b"gimme",
    b"god",
    b"notarget",
    b"fly",
    b"noclip",
    b"give",
    b"kill",
    b"pause",
    b"ping",
    b"name",
    b"color",
    b"rate",
    b"pmodel",
    b"playermodel",
    b"playerskin",
    b"prespawn",
    b"spawn",
    b"begin",
    b"pings",
    b"sv_startdownload",
    b"download",
    b"rate_burstsize",
];

/// `SV_ParseClientCommand(s)`: command `s` of client `self`. One not yet
/// connected (`FLAG_CLIENT` 8 unset) may be refused
/// (`client_preconnect_abort`), its demo then not kept. Commands other
/// than `sentcvar`, `pause`, `prespawn`, `spawn` and `begin` are
/// checked for flooding; the plugins, the vote and map vote commands
/// come first. Handled here: switching weapons automatically, settings
/// (`sentcvar`; one without a value takes the server's default),
/// spectating, joining, choosing a team, being ready, the map lists,
/// records, voice messages, chat (`say`, `say_team`, `tell`), team
/// status, cvar changes, menus, location and record chunks. The engine's
/// commands go to it (`clientcommand`), names limited to 48 visible
/// characters and checked for forbidden words; others are refused.
pub(super) const SV_PARSECLIENTCOMMAND: Rule = Rule {
    function: "SV_ParseClientCommand",
    cvar: "sv_rust_client_cmd",
    code: 0x78716ef7b81446f2,
    parms: &[1],
    returns: 0,
    fields: &["flags", "client_flags", "classname", "team", "ready", "netname", "nextthink", "enemy", "think", "origin", "abuser", "muted", "discardabledemo"],
    globals: &[
        "self",
        "world",
        "team_teams",
        "g_campaign",
        "team_lock",
        "COLOR_TEAM1",
        "COLOR_TEAM2",
        "COLOR_TEAM3",
        "COLOR_TEAM4",
        "warmup_active",
        "ready_restart_happened",
        "timeout_status",
        "map_finished",
        "msg_entity",
        "MSG_ONE",
        "SVC_TEMPENTITY",
        "cmd_records_reply",
        "cmd_records_reply_extra",
        "time",
        "sys_ticrate",
        "client_entity_from_argv_firsttoken",
        "cvar_changes",
    ],
    calls: &[
        "client_preconnect_abort",
        "tokenize_console",
        "argv",
        "cmd_floodcheck",
        "plugin_chain_cmd_client_handle",
        "vote_cmd",
        "map_vote_client_command",
        "vm_stof",
        "vm_strcat",
        "vm_sprint",
        "argv_start_index",
        "argv_end_index",
        "vm_substring",
        "cvar_defstring",
        "client_cvars_parse",
        "client_team_change_kill",
        "spectator_to_player",
        "client_team_change",
        "cvar",
        "plugin_ReadyAllowed",
        "print_all",
        "warmup_note_update",
        "ready_count",
        "cmd_maplist_reply##GET",
        "cmd_lsmaps_reply##GET",
        "vm_WriteByte",
        "cmd_lsmaps2_reply##GET",
        "vm_WriteString",
        "spawn",
        "player_sound_voice_message",
        "chat_say",
        "client_entity_from_argv",
        "trigger_magicear_processmessage_forallears",
        "score_nice_print",
        "menu_select",
        "vm_vtos",
        "floor",
        "cmd_records_reply##GET",
        "print",
        "chat_message_forbidden",
        "client_mute_ifneeded",
        "vm_strdecolorize",
        "vm_strlen",
        "clientcommand",
        "cmd_records_print_think",
    ],
    strings: &[
        "sentcvar",
        "pause",
        "prespawn",
        "spawn",
        "begin",
        "",
        "\n",
        " \"",
        "\"",
        "player",
        "on",
        "off",
        "^1autoswitch turned ",
        "selecteam can only be used in teamgames\n",
        "^7The game has already begun, you must wait until the next map to be able to join a team.\n",
        "red",
        "blue",
        "yellow",
        "pink",
        "selectteam none/red/blue/yellow/pink/auto - \"",
        "\" not recognised\n",
        "sv_ready_restart",
        "sv_ready_restart_repeatable",
        "{1}^2 is ^1NOT^2 ready",
        "{1}^2 is ready",
        "^1Game has already been restarted\n",
        "No records are available on this server.\n",
        "Records on this server:\n",
        "ERROR: usage: tell # playerid text...\n",
        "your location: ",
        "WARNING: Invalid clientcommand by ",
        ": ",
        "Empty Name",
        "name ",
        "~",
    ],
    run: RuleRun::Acts(parse_client_command),
};

/// The text of string value `v`.
fn text(env: &RuleEnv, v: [u32; 3]) -> Vec<u8> {
    env.vm.string(v[0] as i32).to_vec()
}

/// `sprint(self, text)`.
fn tell(env: &mut RuleEnv, text: [u32; 3]) -> anyhow::Result<()> {
    let me = env.global(G_SELF);
    env.call(F_SPRINT, &[ent(me), text])?;
    Ok(())
}

/// `str_sub(s, argv_start_index(from), argv_end_index(-1) -
/// argv_start_index(from))`: the rest of the command from token `from`.
fn rest(env: &mut RuleEnv, s: [u32; 3], from: [u32; 3]) -> anyhow::Result<[u32; 3]> {
    let start = env.call(F_START_INDEX, &[from])?;
    let end = env.call(F_END_INDEX, &[arg(-1.0)])?;
    let again = env.call(F_START_INDEX, &[from])?;
    let length = f32::from_bits(end[0]) - f32::from_bits(again[0]);
    env.call(F_SUBSTRING, &[s, start, arg(length)])
}

/// `self.flags & FLAG_CLIENT`.
fn is_client(env: &RuleEnv) -> anyhow::Result<bool> {
    let me = env.global(G_SELF);
    Ok(bitand(env.field_float(me, FLAGS)?, 8) != 0.0)
}

/// `msg_entity = self; WriteByte(MSG_ONE, SVC_TEMPENTITY);
/// WriteByte(MSG_ONE, kind)`: a temporary entity of `kind` to `self`.
fn temp_entity(env: &mut RuleEnv, kind: f32) -> anyhow::Result<()> {
    env.set_global(G_MSG_ENTITY, env.global(G_SELF));
    let one = [env.global(G_MSG_ONE), 0, 0];
    env.call(F_WRITE_BYTE, &[one, [env.global(G_SVC_TEMPENTITY), 0, 0]])?;
    env.call(F_WRITE_BYTE, &[one, arg(kind)])?;
    Ok(())
}

fn parse_client_command(env: &mut RuleEnv, a: &[[u32; 3]]) -> anyhow::Result<Option<[u32; 3]>> {
    let mut s = a[0];
    if !is_client(env)? {
        if Vm::truth(env.call(F_PRECONNECT_ABORT, &[])?[0]) {
            return done(env);
        }
        let me = env.global(G_SELF);
        env.set_field_float(me, DISCARDABLEDEMO, 1.0)?;
    }
    let mut tokens = f32::from_bits(env.call(F_TOKENIZE, &[s])?[0]);
    let cmd = env.call(F_ARGV, &[arg(0.0)])?;
    let name = text(env, cmd);
    if ![S_SENTCVAR, S_PAUSE, S_PRESPAWN, S_SPAWN, S_BEGIN].iter().any(|&k| env.vm.string(env.string(k)[0] as i32) == name.as_slice())
        && Vm::truth(env.call(F_FLOODCHECK, &[])?[0])
    {
        return done(env);
    }
    if Vm::truth(env.call(F_PLUGINS, &[cmd, arg(tokens)])?[0]) {
        return done(env);
    }
    let me = env.global(G_SELF);
    if Vm::truth(env.call(F_VOTE_CMD, &[s, ent(me)])?[0]) {
        return done(env);
    }
    let first = env.call(F_ARGV, &[arg(0.0)])?;
    if Vm::truth(env.call(F_MAP_VOTE, &[first])?[0]) {
        return done(env);
    }
    match COMMANDS.iter().position(|c| *c == name.as_slice()).unwrap_or(COMMANDS.len() - 1) {
        // autoswitch
        0 => {
            let value = env.call(F_ARGV, &[arg(1.0)])?;
            let on = Vm::truth(env.call(F_STOF, &[value])?[0]);
            let me = env.global(G_SELF);
            let flags = env.field_float(me, CLIENT_FLAGS)?;
            env.set_field_float(me, CLIENT_FLAGS, if on { bitor(flags, 16) } else { bitand(flags, -17) })?;
            let word = env.string(if on { S_ON } else { S_OFF });
            let (head, newline) = (env.string(S_AUTOSWITCH_TURNED), env.string(S_NEWLINE));
            let line = env.call(F_STRCAT, &[head, word, newline])?;
            tell(env, line)?;
        }
        // sentcvar
        1 => {
            if tokens == 2.0 {
                // An undefined cvar: the server's default.
                let start = env.call(F_START_INDEX, &[arg(0.0)])?;
                let end = env.call(F_END_INDEX, &[arg(1.0)])?;
                let again = env.call(F_START_INDEX, &[arg(0.0)])?;
                let length = f32::from_bits(end[0]) - f32::from_bits(again[0]);
                let head = env.call(F_SUBSTRING, &[s, start, arg(length)])?;
                let which = env.call(F_ARGV, &[arg(1.0)])?;
                let default = env.call(F_DEFSTRING, &[which])?;
                let (open, close) = (env.string(S_QUOTE_OPEN), env.string(S_QUOTE));
                s = env.call(F_STRCAT, &[head, open, default, close])?;
                tokens = f32::from_bits(env.call(F_TOKENIZE, &[s])?[0]);
                let _ = tokens;
            }
            env.call(F_CVARS_PARSE, &[])?;
        }
        // spectate
        2 => {
            if is_client(env)? {
                env.call(F_TEAM_CHANGE_KILL, &[arg(-2.0)])?;
            }
        }
        // join
        3 => {
            if is_client(env)? {
                let me = env.global(G_SELF);
                if !env.field_is(me, CLASSNAME, b"player")? && !env.global_true(G_TEAM_LOCK) {
                    env.call(F_TO_PLAYER, &[])?;
                }
            }
        }
        // selectteam
        4 => {
            if !is_client(env)? {
            } else if !env.global_true(G_TEAM_TEAMS) {
                let line = env.string(S_SELECTTEAM_TEAMGAMES);
                tell(env, line)?;
            } else if env.global_true(G_CAMPAIGN) {
            } else if env.global_true(G_TEAM_LOCK) {
                let line = env.string(S_SELECTTEAM_BEGUN);
                tell(env, line)?;
            } else {
                // red, blue, yellow, pink (each read again), auto.
                let mut chosen = None;
                for (k, team) in [(15, Some(G_COLOR_TEAM1)), (16, Some(G_COLOR_TEAM1 + 1)), (17, Some(G_COLOR_TEAM1 + 2)), (18, Some(G_COLOR_TEAM1 + 3)), (usize::MAX, None)] {
                    let which = env.call(F_ARGV, &[arg(1.0)])?;
                    let wanted: &[u8] = if k == usize::MAX { b"auto" } else { env.vm.string(env.string(k)[0] as i32) };
                    if text(env, which) == wanted {
                        chosen = Some(team.map_or((-1f32).to_bits(), |g| env.global(g)));
                        break;
                    }
                }
                match chosen {
                    Some(team) => {
                        env.call(F_TEAM_CHANGE, &[[team, 0, 0]])?;
                    }
                    None => {
                        let which = env.call(F_ARGV, &[arg(1.0)])?;
                        let (head, tail) = (env.string(S_SELECTTEAM_USAGE), env.string(S_NOT_RECOGNISED));
                        let line = env.call(F_STRCAT, &[head, which, tail])?;
                        tell(env, line)?;
                    }
                }
            }
        }
        // ready
        5 => {
            let me = env.global(G_SELF);
            if !(env.field_is(me, CLASSNAME, b"player")? || env.field_float(me, TEAM)? > 0.0) {
                return done(env);
            }
            ready(env)?;
        }
        // maplist, lsmaps
        k @ (6 | 7) => {
            let get = if k == 6 { F_MAPLIST } else { F_LSMAPS };
            for i in 0..4 {
                let line = env.call(get, &[arg(i as f32)])?;
                if text(env, line).is_empty() {
                    break;
                }
                let line = env.call(get, &[arg(i as f32)])?;
                tell(env, line)?;
                let newline = env.string(S_NEWLINE);
                tell(env, newline)?;
            }
        }
        // lsmaps2
        8 => {
            if !env.global_true(G_MAP_FINISHED) && is_client(env)? {
                temp_entity(env, 114.0)?;
                for i in 0..4 {
                    let line = env.call(F_LSMAPS2, &[arg(i as f32)])?;
                    let one = [env.global(G_MSG_ONE), 0, 0];
                    env.call(F_WRITE_STRING, &[one, line])?;
                }
            }
        }
        // records
        9 => {
            let first = [env.global(G_RECORDS_REPLY), 0, 0];
            if text(env, first).is_empty() {
                let line = env.string(S_NO_RECORDS);
                tell(env, line)?;
            } else {
                let line = env.string(S_RECORDS);
                tell(env, line)?;
                tell(env, [env.global(G_RECORDS_REPLY), 0, 0])?;
                if env.global_true(G_RECORDS_REPLY_EXTRA) {
                    let e = env.call(F_SPAWN, &[])?[0];
                    env.set_field_float(e, NEXTTHINK, env.global_float(G_TIME) + env.global_float(G_TICRATE))?;
                    env.set_field(e, ENEMY, env.global(G_SELF))?;
                    env.set_field(e, THINK, env.function(F_RECORDS_THINK))?;
                }
            }
        }
        // voice
        10 => {
            if tokens >= 3.0 {
                let which = env.call(F_ARGV, &[arg(1.0)])?;
                let message = rest(env, s, arg(2.0))?;
                env.call(F_VOICE, &[which, message])?;
            } else {
                let which = env.call(F_ARGV, &[arg(1.0)])?;
                env.call(F_VOICE, &[which, env.string(S_EMPTY)])?;
            }
        }
        // say, say_team
        k @ (11 | 12) => {
            if tokens >= 2.0 {
                let message = rest(env, s, arg(1.0))?;
                let me = env.global(G_SELF);
                let world = env.global(G_WORLD);
                env.call(F_CHAT_SAY, &[ent(me), arg(if k == 12 { 1.0 } else { 0.0 }), ent(world), message, arg(1.0)])?;
            }
        }
        // tell
        13 => {
            let e = env.call(F_ENTITY_FROM_ARGV, &[arg(tokens), arg(1.0)])?[0];
            if Vm::truth(e) && tokens > env.global_float(G_FIRSTTOKEN) {
                let message = rest(env, s, [env.global(G_FIRSTTOKEN), 0, 0])?;
                let me = env.global(G_SELF);
                env.call(F_CHAT_SAY, &[ent(me), arg(0.0), ent(e), message, arg(1.0)])?;
            } else {
                if tokens > env.global_float(G_FIRSTTOKEN) {
                    let message = rest(env, s, [env.global(G_FIRSTTOKEN), 0, 0])?;
                    let me = env.global(G_SELF);
                    let world = env.global(G_WORLD);
                    env.call(F_MAGICEAR, &[ent(me), arg(-1.0), ent(world), message])?;
                }
                let line = env.string(S_TELL_USAGE);
                tell(env, line)?;
            }
        }
        // teamstatus
        14 => {
            let me = env.global(G_SELF);
            env.call(F_SCORE_PRINT, &[ent(me)])?;
        }
        // cvar_changes
        15 => {
            tell(env, [env.global(G_CVAR_CHANGES), 0, 0])?;
        }
        // menu_select
        16 => {
            let which = env.call(F_ARGV, &[arg(1.0)])?;
            let value = env.call(F_ARGV, &[arg(2.0)])?;
            let value = env.call(F_STOF, &[value])?;
            env.call(F_MENU_SELECT, &[which, value])?;
        }
        // mylocation
        17 => {
            let me = env.global(G_SELF);
            let at = env.call(F_VTOS, &[env.field_vector(me, ORIGIN)?])?;
            let (head, newline) = (env.string(S_YOUR_LOCATION), env.string(S_NEWLINE));
            let line = env.call(F_STRCAT, &[head, at, newline])?;
            tell(env, line)?;
        }
        // recordlistchunk with 2 numbers, otherwise the engine's.
        18 if tokens == 3.0 => record_chunk(env)?,
        _ => engine_command(env, s, &name)?,
    }
    done(env)
}

/// The end of a void QuakeC function.
fn done(env: &RuleEnv) -> anyhow::Result<Option<[u32; 3]>> {
    Ok(Some([env.vm.globals[0]; 3]))
}

/// `ready`, for a player or a team member: allowed in warmup, with
/// `sv_ready_restart` or when the modes allow it (`plugin_ReadyAllowed`),
/// once (unless `sv_ready_restart_repeatable`): `self` toggles ready,
/// told to all, the warmup note updated and (outside a timeout) the
/// ready players counted.
fn ready(env: &mut RuleEnv) -> anyhow::Result<()> {
    let allowed = env.global_true(G_WARMUP_ACTIVE) || {
        let name = env.string(S_READY_RESTART);
        f32::from_bits(env.call(F_CVAR, &[name])?[0]) != 0.0
    } || f32::from_bits(env.call(F_READY_ALLOWED, &[])?[0]) != 0.0;
    if !allowed {
        return Ok(());
    }
    let again = env.global_float(G_RESTART_HAPPENED) == 0.0 || {
        let name = env.string(S_READY_REPEATABLE);
        f32::from_bits(env.call(F_CVAR, &[name])?[0]) != 0.0
    };
    if !again {
        let line = env.string(S_RESTARTED);
        return tell(env, line);
    }
    let me = env.global(G_SELF);
    let was = env.field_true(me, READY)?;
    env.set_field_float(me, READY, if was { 0.0 } else { 1.0 })?;
    let netname = [env.field(me, NETNAME)?, 0, 0];
    let message = env.string(if was { S_NOT_READY } else { S_IS_READY });
    let empty = env.string(S_EMPTY);
    // `PRINT_INFO`, a constant the program folds.
    env.call(F_PRINT_ALL, &[arg(1.0), message, netname, empty, empty])?;
    env.call(F_WARMUP_NOTE, &[])?;
    if !env.global_true(G_TIMEOUT_STATUS) {
        env.call(F_READY_COUNT, &[])?;
    }
    Ok(())
}

/// `recordlistchunk n1 n2`: chunk `n2` (1024 characters, below 16) of
/// records reply `n1` (32 for none: empty) sent to `self` as a
/// `NET_TE_CSQC_RECORDLISTCHUNK` (120), outside the map's end and for a
/// connected client.
fn record_chunk(env: &mut RuleEnv) -> anyhow::Result<()> {
    let value = env.call(F_ARGV, &[arg(1.0)])?;
    let value = env.call(F_STOF, &[value])?;
    let n1 = f32::from_bits(env.call(F_FLOOR, &[value])?[0]);
    let value = env.call(F_ARGV, &[arg(2.0)])?;
    let value = env.call(F_STOF, &[value])?;
    let n2 = f32::from_bits(env.call(F_FLOOR, &[value])?[0]);
    if !(n1 >= 0.0 && n1 <= 32.0 && n2 >= 0.0 && n2 < 16.0 && !env.global_true(G_MAP_FINISHED) && is_client(env)?) {
        return Ok(());
    }
    temp_entity(env, 120.0)?;
    let one = [env.global(G_MSG_ONE), 0, 0];
    env.call(F_WRITE_BYTE, &[one, arg(n1)])?;
    env.call(F_WRITE_BYTE, &[one, arg(n2)])?;
    let chunk = if n1 < 32.0 {
        let reply = env.call(F_RECORDS, &[arg(n1)])?;
        env.call(F_SUBSTRING, &[reply, arg(1024.0 * n2), arg(1024.0)])?
    } else {
        env.string(S_EMPTY)
    };
    let one = [env.global(G_MSG_ONE), 0, 0];
    env.call(F_WRITE_STRING, &[one, chunk])?;
    Ok(())
}

/// Any other command: the engine's are passed on (`clientcommand`), a
/// name first checked (not for abusers; forbidden ones make `self`
/// "Empty Name" and muted; muting when needed; past 48 visible
/// characters cut to 47 and marked `~`); others refused with a warning.
fn engine_command(env: &mut RuleEnv, mut s: [u32; 3], name: &[u8]) -> anyhow::Result<()> {
    if !ENGINE_COMMANDS.contains(&name) {
        let me = env.global(G_SELF);
        let netname = [env.field(me, NETNAME)?, 0, 0];
        let (head, colon, newline) = (env.string(S_INVALID), env.string(S_COLON), env.string(S_NEWLINE));
        env.call(F_PRINT, &[head, netname, colon, s, newline])?;
        return Ok(());
    }
    if name == b"name" {
        let start = env.call(F_START_INDEX, &[arg(1.0)])?;
        let mut new = env.call(F_SUBSTRING, &[s, start, arg(-1.0)])?;
        let me = env.global(G_SELF);
        if env.field_float(me, ABUSER)? > 0.0 {
            return Ok(());
        }
        if Vm::truth(env.call(F_FORBIDDEN, &[ent(me), new])?[0]) {
            let me = env.global(G_SELF);
            env.set_field(me, NETNAME, env.string(S_EMPTY_NAME)[0])?;
            let me = env.global(G_SELF);
            env.set_field_float(me, MUTED, 1.0)?;
            return Ok(());
        }
        env.call(F_MUTE, &[new])?;
        let plain = env.call(F_DECOLORIZE, &[new])?;
        if f32::from_bits(env.call(F_STRLEN, &[plain])?[0]) > 48.0 {
            new = env.call(F_SUBSTRING, &[new, arg(0.0), arg(47.0)])?;
            let cut = env.call(F_SUBSTRING, &[new, arg(0.0), arg(47.0)])?;
            let (head, tilde) = (env.string(S_NAME_CMD), env.string(S_TILDE));
            s = env.call(F_STRCAT, &[head, cut, tilde])?;
        }
    }
    let me = env.global(G_SELF);
    env.call(F_CLIENTCOMMAND, &[ent(me), s])?;
    Ok(())
}
