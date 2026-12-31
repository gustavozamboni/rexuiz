//! Votes (`server/vote.qc`): `vote_cmd`, which every client command and
//! the server's `vote` command go through first. Switched by
//! `sv_rust_vote`.

use super::{arg, ent};
use crate::vm::{Rule, RuleEnv, RuleRun, Vm};
use rexuiz_game::quakec::{bitand, bitor};

// Fields.
const FLAGS: usize = 0;
const CLASSNAME: usize = 1;
const ABUSER: usize = 2;
const VOTE_NEXT: usize = 3;
const VOTE_VOTE: usize = 4;
const VOTE_MASTER: usize = 5;

// Globals.
const G_CAMPAIGN: usize = 0;
const G_CALLED: usize = 1;
const G_CALLER: usize = 2;
const G_CALLED_DISPLAY: usize = 3;
const G_CALLED_VOTE: usize = 4;
const G_TIMEOUT_STATUS: usize = 5;
const G_TIME: usize = 6;
const G_REMAP_VOTE: usize = 7;
const G_REMAP_DISPLAY: usize = 8;
const G_NOTE: usize = 9;
const G_CALLED_MASTER: usize = 10;
const G_FINISHED: usize = 11;
const G_ANNOUNCER: usize = 12;

// Calls.
const F_TOKENIZE: usize = 0;
const F_ARGV: usize = 1;
const F_PRINT_TO_CMD: usize = 2;
const F_HELP: usize = 3;
const F_NETNAME: usize = 4;
const F_STRCAT: usize = 5;
const F_CVAR: usize = 6;
const F_PARSE: usize = 7;
const F_FTOS: usize = 8;
const F_NASTY: usize = 9;
const F_REMAP: usize = 10;
const F_ZONE: usize = 11;
const F_NOTE_NEW: usize = 12;
const F_SOUND_ALL: usize = 13;
const F_PRINT_ALL: usize = 14;
const F_COUNT: usize = 15;
const F_STOP: usize = 16;
const F_CVAR_STRING: usize = 17;
const F_PRINT: usize = 18;
const F_PRINT_TO: usize = 19;
const F_LOCALCMD: usize = 20;
const F_NOTE_MESSAGE: usize = 21;

// Strings.
const S_EMPTY: usize = 0;
const S_NEWLINE: usize = 1;
const S_HELP: usize = 2;
const S_UNCONNECTED: usize = 3;
const S_CAMPAIGN: usize = 4;
const S_SUPPLY: usize = 5;
const S_VOTE_FOR: usize = 6;
const S_CALLED_BY: usize = 7;
const S_DOT: usize = 8;
const S_NO_VOTE: usize = 9;
const S_VOTE_CALL: usize = 10;
const S_NOSPECTATORS: usize = 11;
const S_ONLY_PLAYERS: usize = 12;
const S_TIMEOUT: usize = 13;
const S_ALREADY_CALLED: usize = 14;
const S_CAN_NOT_CALL: usize = 15;
const S_EMPTY_VOTE: usize = 16;
const S_WAIT: usize = 17;
const S_SECONDS: usize = 18;
const S_SYNTAX: usize = 19;
const S_VCALL: usize = 20;
const S_VOTE_TIMEOUT: usize = 21;
const S_VOTE_WAIT: usize = 22;
const S_CALLS_A_VOTE: usize = 23;
const S_NOT_OK: usize = 24;
const S_NOT_ALLOWED: usize = 25;
const S_NOT_ALLOWED_STOP: usize = 26;
const S_VOTE_MASTER: usize = 27;
const S_XXX: usize = 28;
const S_MASTER: usize = 29;
const S_CALLS_MASTER: usize = 30;
const S_MASTER_NOT_ALLOWED: usize = 31;
const S_COMMAND_EMPTY: usize = 32;
const S_VDO: usize = 33;
const S_USED_MASTER: usize = 34;
const S_COMMAND_NOT_OK: usize = 35;
const S_NOT_MASTER: usize = 36;
const S_PASSWORD: usize = 37;
const S_ACCEPTED: usize = 38;
const S_LOGGED_IN: usize = 39;
const S_REJECTED: usize = 40;
const S_LOGIN_NOT_ALLOWED: usize = 41;
const S_CONSOLE: usize = 42;
const S_VOTE_CHANGE: usize = 43;
const S_ACCEPTED_VOTE: usize = 44;
const S_SINGLECOUNT: usize = 45;
const S_ALREADY_VOTED: usize = 46;
const S_REJECTED_VOTE: usize = 47;
const S_ABSTAINED: usize = 48;
const S_UNKNOWN: usize = 49;

/// `PRINT_CHAT`, a constant the program folds.
const PRINT_CHAT: f32 = 2.0;

/// `vote_cmd(s, e)`: command `s` from `e` (the world for the server's
/// console). `help` points to `vhelp`; `vote SUBCOMMAND` is handled
/// (both return `TRUE`); any other command returns `FALSE` for the
/// caller to go on. Subcommands: `help`, `status`, `call` (allowed by
/// `sv_vote_call`; players only with `sv_vote_nospectators`; not during
/// a timeout, a vote or for abusers; parsed, waited for (`vote_next`),
/// checked and remapped, then called: `self` votes yes and waits
/// `sv_vote_wait`, the vote lasts `sv_vote_timeout`), `stop` (the caller,
/// the console or masters), `master` (with `sv_vote_master`), `do` (for
/// masters: run at once), `login` (with `sv_vote_master_password`),
/// `yes`, `no`, `abstain` or `dontcare` (once, unless `sv_vote_change`;
/// counted unless `sv_vote_singlecount`).
pub(super) const VOTE_CMD: Rule = Rule {
    function: "vote_cmd",
    cvar: "sv_rust_vote",
    code: 0x6a34b473d9409a10,
    parms: &[1, 1],
    returns: 1,
    fields: &["flags", "classname", "abuser", "vote_next", "vote_vote", "vote_master"],
    globals: &[
        "g_campaign",
        "vote_called",
        "vote_caller",
        "vote_called_vote_display",
        "vote_called_vote",
        "timeout_status",
        "time",
        "vote_remap_vote",
        "vote_remap_display",
        "vote_note",
        "vote_called_master",
        "vote_finished",
        "sv_announcer_extra_vote_now",
    ],
    calls: &[
        "tokenize_console",
        "argv",
        "cmd_print_to",
        "vote_help",
        "vote_netname",
        "vm_strcat",
        "cvar",
        "vote_parse",
        "vm_ftos",
        "vote_check_nasty",
        "vote_remap",
        "str_zone_ifneeded",
        "note_new",
        "sound_play2all",
        "print_all",
        "vote_count",
        "vote_stop",
        "cvar_string",
        "print",
        "print_to",
        "localcmd",
        "vote_note_message",
    ],
    strings: &[
        "",
        "\n",
        "  vote COMMANDS ARGUMENTS. See 'vhelp' for more info.",
        "^1You can't use vote in unconnected state!",
        "^1You can't use vote in campaing mode!",
        "^1You have to supply a vote command. See 'vhelp' for more info.",
        "^7Vote for ",
        "^7 called by ^7",
        "^7.",
        "^1No vote called.",
        "sv_vote_call",
        "sv_vote_nospectators",
        "^1Error: Only players can call a vote.",
        "^1Error: You can not call a vote while a timeout is active.",
        "^1There is already a vote called.",
        "^1Error: You can not call a vote",
        "^1Your vote is empty. See 'vhelp' for more info.",
        "^1You have to wait ^2",
        "^1 seconds before you can again call a vote.",
        "Syntax error in command. See 'vhelp' for more info.",
        "vcall",
        "sv_vote_timeout",
        "sv_vote_wait",
        "^2* ^3{1}^2 calls a vote for {2}",
        "^1This vote is not ok. See 'vhelp' for more info.",
        "^1Vote calling is NOT allowed.",
        "^1You are not allowed to stop that Vote.",
        "sv_vote_master",
        "XXX",
        "^3master",
        "^2* ^3{1}^2 calls a vote to become ^3master^2",
        "^1Vote to become master is NOT allowed.",
        "^1Your command was empty. See 'vhelp' for more info.",
        "vdo",
        "^2* ^3{1}^2 used his ^3master^2 status to do ^2{2}^2",
        "^1This command is not ok. See 'vhelp' for more info.",
        "^1You are NOT a master.  You might need to login or vote to become master first. See 'vhelp' for more info.",
        "sv_vote_master_password",
        "Accepted master login from ",
        "^2* ^3{1}^2 logged in as ^3master^2",
        "REJECTED master login from ",
        "^1Login to become master is NOT allowed.",
        "^1You can't vote from the server console.",
        "sv_vote_change",
        "^1You accepted the vote.",
        "sv_vote_singlecount",
        "^1You have already voted.",
        "^1You rejected the vote.",
        "^1You abstained from your vote.",
        "^1Unknown vote command.",
    ],
    run: RuleRun::Acts(vote_cmd),
};

/// `cmd_print_to(e, text)`, `text` the rule's string `k`.
fn say(env: &mut RuleEnv, e: u32, k: usize) -> anyhow::Result<()> {
    let text = env.string(k);
    env.call(F_PRINT_TO_CMD, &[ent(e), text])?;
    Ok(())
}

/// `cvar(name)`, `name` the rule's string `k`, as a float.
fn cvar(env: &mut RuleEnv, k: usize) -> anyhow::Result<f32> {
    let name = env.string(k);
    Ok(f32::from_bits(env.call(F_CVAR, &[name])?[0]))
}

/// `argv(i)`'s text.
fn word(env: &mut RuleEnv, i: f32) -> anyhow::Result<Vec<u8>> {
    let v = env.call(F_ARGV, &[arg(i)])?;
    Ok(env.vm.string(v[0] as i32).to_vec())
}

fn vote_cmd(env: &mut RuleEnv, a: &[[u32; 3]]) -> anyhow::Result<Option<[u32; 3]>> {
    let (s, e) = (a[0], a[1][0]);
    let argc = env.call(F_TOKENIZE, &[s])?;
    if word(env, 0.0)? == b"help" {
        say(env, e, S_HELP)?;
        return Ok(Some(arg(1.0)));
    }
    if word(env, 0.0)? != b"vote" {
        return Ok(Some(arg(0.0)));
    }
    if Vm::truth(e) && bitand(env.field_float(e, FLAGS)?, 8) == 0.0 {
        say(env, e, S_UNCONNECTED)?;
        return Ok(Some(arg(1.0)));
    }
    if env.global_true(G_CAMPAIGN) {
        say(env, e, S_CAMPAIGN)?;
        return Ok(Some(arg(1.0)));
    }
    // The QuakeC reads `argv(1)` again for each subcommand it tests,
    // each a temporary string: as many reads, for the same strings.
    const SUBCOMMANDS: [&[u8]; 12] = [b"", b"help", b"status", b"call", b"stop", b"master", b"do", b"login", b"yes", b"no", b"abstain", b"dontcare"];
    let mut sub: &[u8] = b"?";
    for name in SUBCOMMANDS {
        if word(env, 1.0)? == name {
            sub = name;
            break;
        }
    }
    match sub {
        b"" => say(env, e, S_SUPPLY)?,
        b"help" => {
            env.call(F_HELP, &[ent(e)])?;
        }
        b"status" => {
            if env.global_true(G_CALLED) {
                let name = env.call(F_NETNAME, &[[env.global(G_CALLER), 0, 0]])?;
                let (head, display, by, dot) = (env.string(S_VOTE_FOR), [env.global(G_CALLED_DISPLAY), 0, 0], env.string(S_CALLED_BY), env.string(S_DOT));
                let line = env.call(F_STRCAT, &[head, display, by, name, dot])?;
                env.call(F_PRINT_TO_CMD, &[ent(e), line])?;
            } else {
                say(env, e, S_NO_VOTE)?;
            }
        }
        b"call" => vote_call(env, s, e, argc)?,
        b"stop" => {
            if !env.global_true(G_CALLED) {
                say(env, e, S_NO_VOTE)?;
            } else if e == env.global(G_CALLER) || !Vm::truth(e) || env.field_true(e, VOTE_MASTER)? {
                env.call(F_STOP, &[ent(e)])?;
            } else {
                say(env, e, S_NOT_ALLOWED_STOP)?;
            }
        }
        b"master" => {
            if cvar(env, S_VOTE_MASTER)? == 0.0 {
                say(env, e, S_MASTER_NOT_ALLOWED)?;
            } else if env.global_true(G_CALLED) {
                say(env, e, S_ALREADY_CALLED)?;
            } else {
                env.set_global_float(G_CALLED, 1.0);
                env.set_global_float(G_CALLED_MASTER, 1.0);
                let text = env.string(S_XXX);
                let kept = env.call(F_ZONE, &[text])?;
                env.set_global(G_CALLED_VOTE, kept[0]);
                let text = env.string(S_MASTER);
                let kept = env.call(F_ZONE, &[text])?;
                env.set_global(G_CALLED_DISPLAY, kept[0]);
                start_vote(env, e)?;
                let name = env.call(F_NETNAME, &[[env.global(G_CALLER), 0, 0]])?;
                let (message, empty) = (env.string(S_CALLS_MASTER), env.string(S_EMPTY));
                env.call(F_PRINT_ALL, &[arg(PRINT_CHAT), message, name, empty, empty])?;
                env.call(F_COUNT, &[])?;
            }
        }
        b"do" => {
            if !Vm::truth(e) || env.field_true(e, VOTE_MASTER)? {
                let dovote = env.call(F_PARSE, &[s, argc])?;
                if env.vm.string(dovote[0] as i32).is_empty() {
                    say(env, e, S_COMMAND_EMPTY)?;
                } else if Vm::truth(env.call(F_NASTY, &[dovote])?[0]) {
                    say(env, e, S_SYNTAX)?;
                } else if Vm::truth({
                    let vdo = env.string(S_VDO);
                    env.call(F_REMAP, &[dovote, vdo, ent(e)])?[0]
                }) {
                    let name = env.call(F_NETNAME, &[ent(e)])?;
                    let (message, display, empty) = (env.string(S_USED_MASTER), [env.global(G_REMAP_DISPLAY), 0, 0], env.string(S_EMPTY));
                    env.call(F_PRINT_ALL, &[arg(PRINT_CHAT), message, name, display, empty])?;
                    let newline = env.string(S_NEWLINE);
                    let line = env.call(F_STRCAT, &[[env.global(G_REMAP_VOTE), 0, 0], newline])?;
                    env.call(F_LOCALCMD, &[line])?;
                } else {
                    say(env, e, S_COMMAND_NOT_OK)?;
                }
            } else {
                say(env, e, S_NOT_MASTER)?;
            }
        }
        b"login" => {
            let name = env.string(S_PASSWORD);
            let password = env.call(F_CVAR_STRING, &[name])?;
            let password = env.vm.string(password[0] as i32).to_vec();
            if password.is_empty() {
                say(env, e, S_LOGIN_NOT_ALLOWED)?;
            } else {
                let granted = password == word(env, 2.0)?;
                if Vm::truth(e) {
                    env.set_field_float(e, VOTE_MASTER, if granted { 1.0 } else { 0.0 })?;
                }
                let name = env.call(F_NETNAME, &[ent(e)])?;
                let newline = env.string(S_NEWLINE);
                if granted {
                    let head = env.string(S_ACCEPTED);
                    env.call(F_PRINT, &[head, name, newline])?;
                    let name = env.call(F_NETNAME, &[ent(e)])?;
                    let (message, empty) = (env.string(S_LOGGED_IN), env.string(S_EMPTY));
                    env.call(F_PRINT_ALL, &[arg(PRINT_CHAT), message, name, empty, empty])?;
                } else {
                    let head = env.string(S_REJECTED);
                    env.call(F_PRINT, &[head, name, newline])?;
                }
            }
        }
        b"yes" => cast(env, e, 1.0, S_ACCEPTED_VOTE)?,
        b"no" => cast(env, e, -1.0, S_REJECTED_VOTE)?,
        b"abstain" | b"dontcare" => cast(env, e, -2.0, S_ABSTAINED)?,
        _ => say(env, e, S_UNKNOWN)?,
    }
    Ok(Some(arg(1.0)))
}

/// A vote started (called or for a master): its note, how long it lasts
/// (`sv_vote_timeout`), the announcer, its caller `e`, who votes yes and
/// may call again after `sv_vote_wait`.
fn start_vote(env: &mut RuleEnv, e: u32) -> anyhow::Result<()> {
    let message = env.function(F_NOTE_MESSAGE);
    let note = env.call(F_NOTE_NEW, &[[message, 0, 0]])?;
    env.set_global(G_NOTE, note[0]);
    let lasts = cvar(env, S_VOTE_TIMEOUT)?;
    env.set_global_float(G_FINISHED, env.global_float(G_TIME) + lasts);
    if !env.vm.string(env.global(G_ANNOUNCER) as i32).is_empty() {
        env.call(F_SOUND_ALL, &[[env.global(G_ANNOUNCER), 0, 0]])?;
    }
    env.set_global(G_CALLER, e);
    if Vm::truth(e) {
        env.set_field_float(e, VOTE_VOTE, 1.0)?;
        let wait = cvar(env, S_VOTE_WAIT)?;
        env.set_field_float(e, VOTE_NEXT, env.global_float(G_TIME) + wait)?;
    }
    Ok(())
}

/// `vote call ...`.
fn vote_call(env: &mut RuleEnv, s: [u32; 3], e: u32, argc: [u32; 3]) -> anyhow::Result<()> {
    if Vm::truth(e) && cvar(env, S_VOTE_CALL)? == 0.0 {
        return say(env, e, S_NOT_ALLOWED);
    }
    if cvar(env, S_NOSPECTATORS)? != 0.0 && Vm::truth(e) && !env.field_is(e, CLASSNAME, b"player")? {
        return say(env, e, S_ONLY_PLAYERS);
    }
    if env.global_true(G_TIMEOUT_STATUS) {
        return say(env, e, S_TIMEOUT);
    }
    if env.global_true(G_CALLED) {
        return say(env, e, S_ALREADY_CALLED);
    }
    if env.field_float(e, ABUSER)? > 0.0 {
        return say(env, e, S_CAN_NOT_CALL);
    }
    let vote = env.call(F_PARSE, &[s, argc])?;
    if env.vm.string(vote[0] as i32).is_empty() {
        return say(env, e, S_EMPTY_VOTE);
    }
    if Vm::truth(e) && env.global_float(G_TIME) < env.field_float(e, VOTE_NEXT)? {
        let left = env.field_float(e, VOTE_NEXT)? - env.global_float(G_TIME);
        let left = env.call(F_FTOS, &[arg(left)])?;
        let (head, tail) = (env.string(S_WAIT), env.string(S_SECONDS));
        let line = env.call(F_STRCAT, &[head, left, tail])?;
        env.call(F_PRINT_TO_CMD, &[ent(e), line])?;
        return Ok(());
    }
    if Vm::truth(env.call(F_NASTY, &[vote])?[0]) {
        return say(env, e, S_SYNTAX);
    }
    let vcall = env.string(S_VCALL);
    if !Vm::truth(env.call(F_REMAP, &[vote, vcall, ent(e)])?[0]) {
        return say(env, e, S_NOT_OK);
    }
    let kept = env.call(F_ZONE, &[[env.global(G_REMAP_VOTE), 0, 0]])?;
    env.set_global(G_CALLED_VOTE, kept[0]);
    let kept = env.call(F_ZONE, &[[env.global(G_REMAP_DISPLAY), 0, 0]])?;
    env.set_global(G_CALLED_DISPLAY, kept[0]);
    env.set_global_float(G_CALLED, 1.0);
    // `vote_called_master` is cleared after the note, before the timeout.
    let message = env.function(F_NOTE_MESSAGE);
    let note = env.call(F_NOTE_NEW, &[[message, 0, 0]])?;
    env.set_global(G_NOTE, note[0]);
    env.set_global_float(G_CALLED_MASTER, 0.0);
    let lasts = cvar(env, S_VOTE_TIMEOUT)?;
    env.set_global_float(G_FINISHED, env.global_float(G_TIME) + lasts);
    if !env.vm.string(env.global(G_ANNOUNCER) as i32).is_empty() {
        env.call(F_SOUND_ALL, &[[env.global(G_ANNOUNCER), 0, 0]])?;
    }
    env.set_global(G_CALLER, e);
    if Vm::truth(e) {
        env.set_field_float(e, VOTE_VOTE, 1.0)?;
        let wait = cvar(env, S_VOTE_WAIT)?;
        env.set_field_float(e, VOTE_NEXT, env.global_float(G_TIME) + wait)?;
    }
    let name = env.call(F_NETNAME, &[[env.global(G_CALLER), 0, 0]])?;
    let (message, display, empty) = (env.string(S_CALLS_A_VOTE), [env.global(G_CALLED_DISPLAY), 0, 0], env.string(S_EMPTY));
    env.call(F_PRINT_ALL, &[arg(PRINT_CHAT), message, name, display, empty])?;
    env.call(F_COUNT, &[])?;
    Ok(())
}

/// `vote yes`, `no` or `abstain`: with a vote called, from a client
/// that has not voted (or with `sv_vote_change`), told (`print_to`, or
/// `cmd_print_to` for abstaining), its vote set, then counted unless
/// `sv_vote_singlecount`.
fn cast(env: &mut RuleEnv, e: u32, vote: f32, told: usize) -> anyhow::Result<()> {
    if !env.global_true(G_CALLED) {
        return say(env, e, S_NO_VOTE);
    }
    if !Vm::truth(e) {
        return say(env, e, S_CONSOLE);
    }
    let empty = env.string(S_EMPTY);
    if !(env.field_float(e, VOTE_VOTE)? == 0.0 || cvar(env, S_VOTE_CHANGE)? != 0.0) {
        let text = env.string(S_ALREADY_VOTED);
        env.call(F_PRINT_TO, &[ent(e), arg(PRINT_CHAT), text, empty, empty, empty])?;
        return Ok(());
    }
    if told == S_ABSTAINED {
        say(env, e, told)?;
    } else {
        let text = env.string(told);
        env.call(F_PRINT_TO, &[ent(e), arg(PRINT_CHAT), text, empty, empty, empty])?;
    }
    env.set_field_float(e, VOTE_VOTE, vote)?;
    if cvar(env, S_SINGLECOUNT)? == 0.0 {
        env.call(F_COUNT, &[])?;
    }
    Ok(())
}

/// `vote_netname(e)`: a client's name and number (`NAME^0#3`), or for
/// the world (the server's console) `sv_adminnick`, else `hostname`.
pub(super) const VOTE_NETNAME: Rule = Rule {
    function: "vote_netname",
    cvar: "sv_rust_vote",
    code: 0x5d60d73b00e8f3b7,
    parms: &[1],
    returns: 1,
    fields: &["netname"],
    globals: &[],
    calls: &["vm_num_for_edict", "vm_ftos", "vm_strcat", "cvar_string"],
    strings: &["^0#", "sv_adminnick", "hostname"],
    run: RuleRun::Acts(|env, a| {
        let e = a[0][0];
        if Vm::truth(e) {
            let name = env.field(e, 0)?;
            let number = env.call(0, &[ent(e)])?;
            let number = env.call(1, &[number])?;
            let mark = env.string(0);
            return Ok(Some(env.call(2, &[[name, 0, 0], mark, number])?));
        }
        let nick = env.string(1);
        let named = env.call(3, &[nick])?;
        if !env.vm.string(named[0] as i32).is_empty() {
            return Ok(Some(env.call(3, &[nick])?));
        }
        let host = env.string(2);
        Ok(Some(env.call(3, &[host])?))
    }),
};

/// `vote_check_nasty(cmd)`: `TRUE` if `cmd` holds `;`, a line break,
/// a carriage return or `$` (another command or a cvar's value).
pub(super) const VOTE_CHECK_NASTY: Rule = Rule {
    function: "vote_check_nasty",
    cvar: "sv_rust_vote",
    code: 0xe867c0abe91c2792,
    parms: &[1],
    returns: 1,
    fields: &[],
    globals: &[],
    calls: &["vm_strstrofs"],
    strings: &[";", "\n", "\r", "$"],
    run: RuleRun::Acts(|env, a| {
        for k in 0..4 {
            let part = env.string(k);
            if f32::from_bits(env.call(0, &[a[0], part, arg(0.0)])?[0]) >= 0.0 {
                return Ok(Some(arg(1.0)));
            }
        }
        Ok(Some(arg(0.0)))
    }),
};

/// `vote_parse(s, argc)`: the words of the tokenized command `s` from
/// the third on (`""` with fewer than three), as written.
pub(super) const VOTE_PARSE: Rule = Rule {
    function: "vote_parse",
    cvar: "sv_rust_vote",
    code: 0xdb149ed4446f0436,
    parms: &[1, 1],
    returns: 1,
    fields: &[],
    globals: &[],
    calls: &["argv_start_index", "argv_end_index", "vm_substring"],
    strings: &[""],
    run: RuleRun::Acts(|env, a| {
        if f32::from_bits(a[1][0]) < 3.0 {
            return Ok(Some(env.string(0)));
        }
        let first = env.call(0, &[arg(2.0)])?;
        let end = f32::from_bits(env.call(1, &[arg(-1.0)])?[0]);
        let again = f32::from_bits(env.call(0, &[arg(2.0)])?[0]);
        Ok(Some(env.call(2, &[a[0], first, arg(end - again)])?))
    }),
};

/// `vote_stop(e)`: the vote stopped by `e`, told to everyone; its
/// caller stopping it waits `sv_vote_stop` before calling again.
pub(super) const VOTE_STOP: Rule = Rule {
    function: "vote_stop",
    cvar: "sv_rust_vote",
    code: 0xf0fe451b7148e887,
    parms: &[1],
    returns: 0,
    fields: &["vote_next"],
    globals: &["vote_caller", "time"],
    calls: &["vote_netname", "print_all", "cvar", "vote_reset"],
    strings: &["^2* ^3{1}^2 stopped ^3{2}^2's vote", "", "sv_vote_stop"],
    run: RuleRun::Acts(|env, a| {
        let e = a[0][0];
        let by = env.call(0, &[ent(e)])?;
        let caller = env.call(0, &[[env.global(0), 0, 0]])?;
        let (message, empty) = (env.string(0), env.string(1));
        env.call(1, &[arg(PRINT_CHAT), message, by, caller, empty])?;
        let caller = env.global(0);
        if e == caller && Vm::truth(caller) {
            let name = env.string(2);
            let wait = f32::from_bits(env.call(2, &[name])?[0]);
            env.set_field_float(caller, 0, env.global_float(1) + wait)?;
        }
        env.call(3, &[])?;
        Ok(Some([env.vm.globals[0]; 3]))
    }),
};

/// The end of a vote, `vote_accept`, `vote_reject` or `vote_timeout`:
/// told to everyone with message `k`.
fn vote_told(env: &mut RuleEnv, k: usize) -> anyhow::Result<()> {
    let name = env.call(0, &[[env.global(0), 0, 0]])?;
    let (message, display, empty) = (env.string(k), [env.global(1), 0, 0], env.string(0));
    env.call(1, &[arg(PRINT_CHAT), message, name, display, empty])?;
    Ok(())
}

/// `vote_accept`: the vote passed, told to everyone. A master vote
/// makes its caller a master, any other runs its command; its caller
/// may call again at once. Then `sv_announcer_extra_vote_passed`.
pub(super) const VOTE_ACCEPT: Rule = Rule {
    function: "vote_accept",
    cvar: "sv_rust_vote",
    code: 0x253cc91e35cb4c88,
    parms: &[],
    returns: 0,
    fields: &["vote_master", "vote_next"],
    globals: &["vote_caller", "vote_called_vote_display", "vote_called_master", "vote_called_vote", "sv_announcer_extra_vote_passed"],
    calls: &["vote_netname", "print_all", "vm_strcat", "localcmd", "vote_reset", "sound_play2all"],
    strings: &["", "^2* ^3{1}^2's vote for ^1{2}^2 was accepted", "\n"],
    run: RuleRun::Acts(|env, _| {
        vote_told(env, 1)?;
        let caller = env.global(0);
        if env.global_true(2) {
            if Vm::truth(caller) {
                env.set_field_float(caller, 0, 1.0)?;
            }
        } else {
            let newline = env.string(2);
            let line = env.call(2, &[[env.global(3), 0, 0], newline])?;
            env.call(3, &[line])?;
        }
        let caller = env.global(0);
        if Vm::truth(caller) {
            env.set_field_float(caller, 1, 0.0)?;
        }
        env.call(4, &[])?;
        // The sound's string tested, not its text.
        if Vm::truth(env.global(4)) {
            env.call(5, &[[env.global(4), 0, 0]])?;
        }
        Ok(Some([env.vm.globals[0]; 3]))
    }),
};

/// `vote_reject`: the vote failed, told to everyone; new clients wait
/// (`vote_was_rejected`). `sv_announcer_extra_vote_failed` follows if
/// the passed sound is set, as the QuakeC tests that one.
pub(super) const VOTE_REJECT: Rule = Rule {
    function: "vote_reject",
    cvar: "sv_rust_vote",
    code: 0xa721f393e16506c0,
    parms: &[],
    returns: 0,
    fields: &[],
    globals: &["vote_caller", "vote_called_vote_display", "vote_was_rejected", "sv_announcer_extra_vote_passed", "sv_announcer_extra_vote_failed"],
    calls: &["vote_netname", "print_all", "vote_reset", "sound_play2all"],
    strings: &["", "^2* ^3{1}^2's vote for {2}^2 was rejected"],
    run: RuleRun::Acts(|env, _| {
        vote_told(env, 1)?;
        env.set_global_float(2, 1.0);
        env.call(2, &[])?;
        if Vm::truth(env.global(3)) {
            env.call(3, &[[env.global(4), 0, 0]])?;
        }
        Ok(Some([env.vm.globals[0]; 3]))
    }),
};

/// `vote_timeout`: the vote ran out of time, told to everyone; the
/// failed sound as for `vote_reject`.
pub(super) const VOTE_TIMEOUT: Rule = Rule {
    function: "vote_timeout",
    cvar: "sv_rust_vote",
    code: 0xab22b020c92c2b5a,
    parms: &[],
    returns: 0,
    fields: &[],
    globals: &["vote_caller", "vote_called_vote_display", "sv_announcer_extra_vote_passed", "sv_announcer_extra_vote_failed"],
    calls: &["vote_netname", "print_all", "vote_reset", "sound_play2all"],
    strings: &["", "^2* ^3{1}^2's vote for {2}^2 timed out"],
    run: RuleRun::Acts(|env, _| {
        vote_told(env, 1)?;
        env.call(2, &[])?;
        if Vm::truth(env.global(2)) {
            env.call(3, &[[env.global(3), 0, 0]])?;
        }
        Ok(Some([env.vm.globals[0]; 3]))
    }),
};

/// `vote_command_in_list(cmd, list)`: `TRUE` if `cmd` is a word of the
/// space-separated `list`; `gotomap` and `chmap` stand for each other.
pub(super) const VOTE_COMMAND_IN_LIST: Rule = Rule {
    function: "vote_command_in_list",
    cvar: "sv_rust_vote",
    code: 0x3d520ee15d62687c,
    parms: &[1, 1],
    returns: 1,
    fields: &[],
    globals: &[],
    calls: &["vm_strcat", "vm_strstrofs"],
    strings: &[" ", "gotomap", "chmap", " chmap ", " gotomap "],
    run: RuleRun::Acts(|env, a| {
        let space = env.string(0);
        let list = env.call(0, &[space, a[1], space])?;
        let word = env.call(0, &[space, a[0], space])?;
        if f32::from_bits(env.call(1, &[list, word, arg(0.0)])?[0]) >= 0.0 {
            return Ok(Some(arg(1.0)));
        }
        let cmd = env.vm.string(a[0][0] as i32).to_vec();
        for (name, other) in [(1, 3), (2, 4)] {
            if cmd == env.vm.string(env.string(name)[0] as i32) {
                let other = env.string(other);
                if f32::from_bits(env.call(1, &[list, other, arg(0.0)])?[0]) >= 0.0 {
                    return Ok(Some(arg(1.0)));
                }
            }
        }
        Ok(Some(arg(0.0)))
    }),
};

/// `vote_allowed(cmd, tag)`: `TRUE` if `cmd` is in `sv_vote_commands`,
/// or for masters (`tag` `vdo`) in `sv_vote_master_commands`, or else
/// in `sv_vote_only_commands`.
pub(super) const VOTE_ALLOWED: Rule = Rule {
    function: "vote_allowed",
    cvar: "sv_rust_vote",
    code: 0x74be47551a5c22d1,
    parms: &[1, 1],
    returns: 1,
    fields: &[],
    globals: &[],
    calls: &["cvar_string", "vote_command_in_list"],
    strings: &["sv_vote_commands", "vdo", "sv_vote_master_commands", "sv_vote_only_commands"],
    run: RuleRun::Acts(|env, a| {
        let more = if env.vm.string(a[1][0] as i32) == env.vm.string(env.string(1)[0] as i32) { 2 } else { 3 };
        for k in [0, more] {
            let name = env.string(k);
            let list = env.call(0, &[name])?;
            if Vm::truth(env.call(1, &[a[0], list])?[0]) {
                return Ok(Some(arg(1.0)));
            }
        }
        Ok(Some(arg(0.0)))
    }),
};

/// `vote_reset`: no vote any more. The clients' votes cleared (entities
/// up to `client_max_count`), the vote's texts freed, its note removed.
pub(super) const VOTE_RESET: Rule = Rule {
    function: "vote_reset",
    cvar: "sv_rust_vote",
    code: 0xd1ce3032b0745bc2,
    parms: &[],
    returns: 0,
    fields: &["flags", "vote_vote"],
    globals: &["client_max_count", "vote_called", "vote_called_vote", "vote_called_vote_display", "vote_called_master", "vote_finished", "vote_note"],
    calls: &["nextent", "vm_num_for_edict", "str_unzone_ifneeded", "vote_note_clear", "remove"],
    strings: &[],
    run: RuleRun::Acts(|env, _| {
        let mut e = 0;
        loop {
            e = env.call(0, &[ent(e)])?[0];
            if !Vm::truth(e) || !(f32::from_bits(env.call(1, &[ent(e)])?[0]) <= env.global_float(0)) {
                break;
            }
            if bitand(env.field_float(e, 0)?, 8) != 0.0 {
                env.set_field_float(e, 1, 0.0)?;
            }
        }
        if env.global_true(1) {
            env.call(2, &[[env.global(2), 0, 0]])?;
            env.call(2, &[[env.global(3), 0, 0]])?;
        }
        env.set_global_float(1, 0.0);
        env.set_global_float(4, 0.0);
        env.set_global_float(5, 0.0);
        env.call(3, &[])?;
        if Vm::truth(env.global(6)) {
            env.call(4, &[[env.global(6), 0, 0]])?;
        }
        env.set_global(6, 0);
        Ok(Some([env.vm.globals[0]; 3]))
    }),
};

/// `vote_client_connect`, as a client (`self`) connects: it may call a
/// vote after `sv_vote_wait` s if the last one was rejected, else from
/// the time `sv_vote_delay` (a time, not a wait, as in the QuakeC).
pub(super) const VOTE_CLIENT_CONNECT: Rule = Rule {
    function: "vote_client_connect",
    cvar: "sv_rust_vote",
    code: 0x61da9417951e9081,
    parms: &[],
    returns: 0,
    fields: &["vote_next"],
    globals: &["vote_was_rejected", "self", "time"],
    calls: &["cvar"],
    strings: &["sv_vote_wait", "sv_vote_delay"],
    run: RuleRun::Acts(|env, _| {
        let me = env.global(1);
        if env.global_true(0) {
            let name = env.string(0);
            let wait = f32::from_bits(env.call(0, &[name])?[0]);
            env.set_field_float(me, 0, env.global_float(2) + wait)?;
        } else {
            let name = env.string(1);
            let delay = f32::from_bits(env.call(0, &[name])?[0]);
            env.set_field_float(me, 0, delay)?;
        }
        Ok(Some([env.vm.globals[0]; 3]))
    }),
};

/// `vote_client_disconnect`: the vote stopped if its caller (`self`)
/// leaves.
pub(super) const VOTE_CLIENT_DISCONNECT: Rule = Rule {
    function: "vote_client_disconnect",
    cvar: "sv_rust_vote",
    code: 0xfae819e5fb0fe9ff,
    parms: &[],
    returns: 0,
    fields: &[],
    globals: &["vote_caller", "self"],
    calls: &["vote_stop"],
    strings: &[],
    run: RuleRun::Acts(|env, _| {
        if env.global(0) == env.global(1) {
            env.call(0, &[[env.global(0), 0, 0]])?;
        }
        Ok(Some([env.vm.globals[0]; 3]))
    }),
};

/// `vote_note_message`, the vote's note (`self`) for client `other`:
/// its first line, then the client's vote (abstaining shows as no) or
/// the keys to vote; the vote's text and its bar.
pub(super) const VOTE_NOTE_MESSAGE: Rule = Rule {
    function: "vote_note_message",
    cvar: "sv_rust_vote",
    code: 0xeb003359809762a5,
    parms: &[],
    returns: 0,
    fields: &["message", "vote_vote", "target", "target2"],
    globals: &["self", "other", "vote_note_message1", "vote_called_vote_display", "vote_note_bar"],
    calls: &["vm_strcat"],
    strings: &["Your vote: ^2Yes", "Your vote: ^1No", "^3{vyes} ^2Yes   ^3{vno} ^1No"],
    run: RuleRun::Acts(|env, _| {
        let (me, other) = (env.global(0), env.global(1));
        env.set_field(me, 0, env.global(2))?;
        let vote = env.field_float(other, 1)?;
        let k = if vote > 0.0 { 0 } else if vote < 0.0 { 1 } else { 2 };
        let (message, line) = ([env.field(me, 0)?, 0, 0], env.string(k));
        let message = env.call(0, &[message, line])?;
        env.set_field(me, 0, message[0])?;
        env.set_field(me, 2, env.global(3))?;
        env.set_field(me, 3, env.global(4))?;
        Ok(Some([env.vm.globals[0]; 3]))
    }),
};

/// `vote_count`: the votes counted, the vote decided if it can be.
///
/// Counted: real clients (`clienttype` 1) among the first
/// `client_max_count` entities, one per address past
/// `sv_vote_limit_from_single_address` (the caller always). Abstaining
/// counts `-2`, and once the vote's time is over spectators in no team
/// (`team` below 0). Players (`classname` `player` or a team above 0)
/// are counted apart: with `sv_vote_nospectators` and any of them, only
/// they count. Once the time is over, those who did not vote abstain by
/// the share `sv_vote_players_auto_abstain` (bounded to 0–1).
///
/// A master vote with a single person is refused. Otherwise, with
/// `sv_vote_majority_factor` bounded to 0.5–0.999, the vote passes past
/// that share of the voters and fails at its rest. Once the time is
/// over, with `sv_vote_simple_majority_factor` (bounded from the first
/// factor to 0.999) a majority of that share of those who voted wins,
/// fewer fail, none times out; without it the vote times out. Each end
/// is told (`vote_spam`), and the note updated.
pub(super) const VOTE_COUNT: Rule = Rule {
    function: "vote_count",
    cvar: "sv_rust_vote",
    code: 0xce675fcb8bda8bc5,
    parms: &[],
    returns: 0,
    fields: &["flags", "vote_vote", "classname", "team", "vote_next"],
    globals: &[
        "yescount",
        "nocount",
        "realplayeryescount",
        "realplayernocount",
        "client_max_count",
        "vote_caller",
        "time",
        "vote_finished",
        "vote_called_master",
        "yescount_target",
        "nocount_target",
    ],
    calls: &[
        "cvar",
        "nextent",
        "vm_num_for_edict",
        "clienttype",
        "vote_check_dup_ip",
        "cmd_print_to",
        "vote_reset",
        "vote_note_update",
        "bound",
        "vote_spam",
        "vote_accept",
        "vote_reject",
        "vote_timeout",
        "min",
        "floor",
    ],
    strings: &[
        "sv_vote_limit_from_single_address",
        "player",
        "sv_vote_nospectators",
        "sv_vote_players_auto_abstain",
        "^1You are the only player on this server so you can not become vote master.",
        "sv_vote_majority_factor",
        "sv_vote_simple_majority_factor",
        "yes",
        "no",
        "timeout",
    ],
    run: RuleRun::Acts(vote_count),
};

fn vote_count(env: &mut RuleEnv, _: &[[u32; 3]]) -> anyhow::Result<Option<[u32; 3]>> {
    const YES: usize = 0;
    const NO: usize = 1;
    const REAL_YES: usize = 2;
    const REAL_NO: usize = 3;
    const MAX: usize = 4;
    const CALLER: usize = 5;
    const TIME: usize = 6;
    const FINISHED: usize = 7;
    const MASTER: usize = 8;
    const YES_TARGET: usize = 9;
    const NO_TARGET: usize = 10;
    let cvar = |env: &mut RuleEnv, k: usize| -> anyhow::Result<f32> {
        let name = env.string(k);
        Ok(f32::from_bits(env.call(0, &[name])?[0]))
    };
    let add = |env: &mut RuleEnv, g: usize| env.set_global_float(g, env.global_float(g) + 1.0);
    let (mut players, mut abstain) = (0.0f32, 0.0f32);
    let (mut real_abstain, mut real_players) = (0.0f32, 0.0f32);
    for g in [YES, NO, REAL_YES, REAL_NO] {
        env.set_global_float(g, 0.0);
    }
    let single = cvar(env, 0)?;
    let mut e = 0;
    loop {
        e = env.call(1, &[ent(e)])?[0];
        if !Vm::truth(e) || !(f32::from_bits(env.call(2, &[ent(e)])?[0]) <= env.global_float(MAX)) {
            break;
        }
        if bitand(env.field_float(e, 0)?, 8) == 0.0 || f32::from_bits(env.call(3, &[ent(e)])?[0]) != 1.0 {
            continue;
        }
        if single > 0.0 && e != env.global(CALLER) && Vm::truth(env.call(4, &[ent(e), arg(single)])?[0]) {
            continue;
        }
        let vote = env.field_float(e, 1)?;
        let player = env.field_is(e, 2, b"player")?;
        if vote == -1.0 {
            add(env, NO);
        } else if vote == 1.0 {
            add(env, YES);
        } else if vote == -2.0 || (env.global_float(TIME) > env.global_float(FINISHED) && !player && env.field_float(e, 3)? < 0.0) {
            abstain += 1.0;
        }
        players += 1.0;
        if player || env.field_float(e, 3)? > 0.0 {
            if vote == -1.0 {
                add(env, REAL_NO);
            } else if vote == 1.0 {
                add(env, REAL_YES);
            } else if vote == -2.0 {
                real_abstain += 1.0;
            }
            real_players += 1.0;
        }
    }
    if Vm::truth(cvar(env, 2)?.to_bits()) && real_players > 0.0 {
        env.set_global(YES, env.global(REAL_YES));
        env.set_global(NO, env.global(REAL_NO));
        abstain = real_abstain;
        players = real_players;
    }
    let (yes, no) = (env.global_float(YES), env.global_float(NO));
    let bound = |env: &mut RuleEnv, lo: f32, v: f32, hi: f32| -> anyhow::Result<f32> { Ok(f32::from_bits(env.call(8, &[arg(lo), arg(v), arg(hi)])?[0])) };
    if env.global_float(TIME) > env.global_float(FINISHED) {
        let silent = players - no - yes - abstain;
        let share = cvar(env, 3)?;
        abstain += silent * bound(env, 0.0, share, 1.0)?;
    }
    if env.global_true(MASTER) && players == 1.0 {
        let (caller, text) = (env.global(CALLER), env.string(4));
        env.call(5, &[ent(caller), text])?;
        let caller = env.global(CALLER);
        if Vm::truth(caller) {
            env.set_field_float(caller, 4, 0.0)?;
        }
        env.call(6, &[])?;
        env.call(7, &[])?;
        return Ok(Some([env.vm.globals[0]; 3]));
    }
    let majority = cvar(env, 5)?;
    let ratio = bound(env, 0.5, majority, 0.999)?;
    let simple = cvar(env, 6)?;
    env.set_global_float(YES_TARGET, (players - abstain) * ratio);
    env.set_global_float(NO_TARGET, (players - abstain) * (1.0 - ratio));
    let silent = |yes: f32, no: f32| players - yes - no - abstain;
    if yes > env.global_float(YES_TARGET) {
        let word = env.string(7);
        env.call(9, &[arg(abstain), arg(silent(yes, no)), arg(-1.0), word])?;
        env.call(10, &[])?;
    } else if no >= env.global_float(NO_TARGET) {
        let word = env.string(8);
        env.call(9, &[arg(abstain), arg(silent(yes, no)), arg(-1.0), word])?;
        env.call(11, &[])?;
    } else if env.global_float(TIME) > env.global_float(FINISHED) {
        if Vm::truth(simple.to_bits()) {
            let factor = bound(env, ratio, simple, 0.999)?;
            let end = if yes > (yes + no) * factor {
                7
            } else if yes + no > 0.0 {
                8
            } else {
                9
            };
            let left = silent(yes, no);
            let least = env.call(13, &[arg((players - abstain) * ratio), arg((yes + no) * factor)])?;
            let need = f32::from_bits(env.call(14, &[least])?[0]) + 1.0;
            let word = env.string(end);
            env.call(9, &[arg(abstain), arg(left), arg(need), word])?;
            env.call(match end { 7 => 10, 8 => 11, _ => 12 }, &[])?;
        } else {
            let left = silent(yes, no);
            let need = f32::from_bits(env.call(14, &[arg((players - abstain) * ratio)])?[0]) + 1.0;
            let word = env.string(9);
            env.call(9, &[arg(abstain), arg(left), arg(need), word])?;
            env.call(12, &[])?;
        }
    }
    env.call(7, &[])?;
    Ok(Some([env.vm.globals[0]; 3]))
}

/// `vote_spam(abstain, notvoters, mincount, result)`: the vote's
/// results told to everyone: yes and no counts, the count needed (with
/// `mincount` 0 or more, rounded up), those who did not care (rounded
/// down) and those who did not vote (rounded up). `result` is not shown.
pub(super) const VOTE_SPAM: Rule = Rule {
    function: "vote_spam",
    cvar: "sv_rust_vote",
    code: 0x7c3d8ee6a4f4106f,
    parms: &[1, 1, 1, 1],
    returns: 0,
    fields: &[],
    globals: &["yescount", "nocount"],
    calls: &["vm_ftos", "ceil", "floor", "print_all_long"],
    strings: &[
        "^2* vote results: ^1{1}^2:^1{2}^2 (^1{3}^2 needed), ^1{4}^2 didn't care, ^1{5}^2 didn't vote",
        "^2* vote results: ^1{1}^2:^1{2}^2, ^1{3}^2 didn't care, ^1{4}^2 didn't have to vote",
        "",
    ],
    run: RuleRun::Acts(|env, a| {
        let (abstain, silent, least) = (a[0], a[1], a[2]);
        let yes = env.call(0, &[[env.global(0), 0, 0]])?;
        let no = env.call(0, &[[env.global(1), 0, 0]])?;
        let empty = env.string(2);
        if f32::from_bits(least[0]) >= 0.0 {
            let least = env.call(1, &[least])?;
            let least = env.call(0, &[least])?;
            let abstain = env.call(2, &[abstain])?;
            let abstain = env.call(0, &[abstain])?;
            let silent = env.call(1, &[silent])?;
            let silent = env.call(0, &[silent])?;
            let text = env.string(0);
            env.call(3, &[arg(PRINT_CHAT), text, yes, no, least, abstain, silent, empty])?;
        } else {
            let abstain = env.call(2, &[abstain])?;
            let abstain = env.call(0, &[abstain])?;
            let silent = env.call(1, &[silent])?;
            let silent = env.call(0, &[silent])?;
            let text = env.string(1);
            env.call(3, &[arg(PRINT_CHAT), text, yes, no, abstain, silent, empty, empty])?;
        }
        Ok(Some([env.vm.globals[0]; 3]))
    }),
};

/// `vote_check_dup_ip(e, count)`: `TRUE` if `e`'s vote is not counted,
/// `count` real clients from its address with the same vote coming
/// before it (in the entities' order) already counted.
pub(super) const VOTE_CHECK_DUP_IP: Rule = Rule {
    function: "vote_check_dup_ip",
    cvar: "sv_rust_vote",
    code: 0xda1ea465d8e0db8e,
    parms: &[1, 1],
    returns: 1,
    fields: &["flags", "vote_vote", "netaddress"],
    globals: &["client_max_count"],
    calls: &["nextent", "vm_num_for_edict", "clienttype"],
    strings: &[],
    run: RuleRun::Acts(|env, a| {
        let (e, mut count) = (a[0][0], f32::from_bits(a[1][0]));
        let mut h = 0;
        loop {
            h = env.call(0, &[ent(h)])?[0];
            if !Vm::truth(h) || !(f32::from_bits(env.call(1, &[ent(h)])?[0]) <= env.global_float(0)) {
                return Ok(Some(arg(0.0)));
            }
            if bitand(env.field_float(h, 0)?, 8) == 0.0 || f32::from_bits(env.call(2, &[ent(h)])?[0]) != 1.0 {
                continue;
            }
            if env.field_float(h, 1)? != env.field_float(e, 1)? {
                continue;
            }
            let (here, there) = (env.field(h, 2)?, env.field(e, 2)?);
            if env.vm.string(here as i32) != env.vm.string(there as i32) {
                continue;
            }
            if count <= 0.0 {
                return Ok(Some(arg(1.0)));
            }
            if h == e {
                return Ok(Some(arg(0.0)));
            }
            count -= 1.0;
        }
    }),
};

/// `vote_validate_map(m, e)`: the map `m` stands for, or the null
/// string with `e` told why: no such map, a recent map (unless
/// `sv_vote_override_mostrecent`), or one without the current game
/// type (or those of `game_type_vote_mapinfo_mask`).
pub(super) const VOTE_VALIDATE_MAP: Rule = Rule {
    function: "vote_validate_map",
    cvar: "sv_rust_vote",
    code: 0xb6579d4d6ae63f5d,
    parms: &[1, 1],
    returns: 1,
    fields: &[],
    globals: &["game_type_vote_mapinfo_mask"],
    calls: &["map_info_fix_name", "cvar", "map_info_get_game_types", "game_type_current", "map_info_type_from_game_type", "vm_strcat", "cmd_print_to", "map_is_recent"],
    strings: &[
        "This map is not available on this server.",
        "sv_vote_override_mostrecent",
        "^1Invalid mapname, \"^3",
        "^1\" does not support the current game mode.",
        "This server does not allow for recent maps to be played again. Please be patient for some rounds.",
    ],
    run: RuleRun::Acts(|env, a| {
        let e = a[1][0];
        let m = env.call(0, &[a[0]])?;
        let tell = |env: &mut RuleEnv, text: [u32; 3]| -> anyhow::Result<Option<[u32; 3]>> {
            env.call(6, &[ent(e), text])?;
            Ok(Some([0; 3]))
        };
        if !Vm::truth(m[0]) {
            let text = env.string(0);
            return tell(env, text);
        }
        let name = env.string(1);
        if !Vm::truth(env.call(1, &[name])?[0]) && Vm::truth(env.call(7, &[m])?[0]) {
            let text = env.string(4);
            return tell(env, text);
        }
        let types = f32::from_bits(env.call(2, &[m])?[0]);
        let current = env.call(3, &[])?;
        let wanted = f32::from_bits(env.call(4, &[current])?[0]);
        let wanted = bitor(wanted, env.global_float(0) as i32);
        if Vm::truth(bitand(types, wanted as i32).to_bits()) {
            return Ok(Some(m));
        }
        let (head, tail) = (env.string(2), env.string(3));
        let text = env.call(5, &[head, m, tail])?;
        tell(env, text)
    }),
};

/// `vote_remap(s, tag, e)`: the vote or master command `s` (`tag`
/// `vcall` or `vdo`) checked and made ready: allowed (`vote_allowed`),
/// with its argument for maps and kicks; `chmap` becomes `gotomap`, the
/// map checked (`vote_validate_map`); kicks name their victim
/// (`vote_kick_victim_get`). Sets `vote_remap_vote` (run) and
/// `vote_remap_display` (shown); `FALSE` if refused.
pub(super) const VOTE_REMAP: Rule = Rule {
    function: "vote_remap",
    cvar: "sv_rust_vote",
    code: 0x70e1810cb81d7c2b,
    parms: &[1, 1, 1],
    returns: 1,
    fields: &["netname"],
    globals: &["vote_remap_vote", "vote_remap_display", "vote_kick_victim_newcommand", "vote_kick_victim_reason"],
    calls: &[
        "tokenize_console",
        "argv",
        "vote_allowed",
        "argv_start_index",
        "argv_end_index",
        "vm_substring",
        "vm_strcat",
        "vote_validate_map",
        "vote_kick_victim_get",
        "str_zone_ifneeded",
    ],
    strings: &["chmap", "gotomap", "kick", "kickban", "gotomap ", "^1", " (^7", "^1): "],
    run: RuleRun::Acts(|env, a| {
        let (mut s, tag, e) = (a[0], a[1], a[2][0]);
        let word = |env: &mut RuleEnv| -> anyhow::Result<Vec<u8>> {
            let v = env.call(1, &[arg(0.0)])?;
            Ok(env.vm.string(v[0] as i32).to_vec())
        };
        let named = |env: &RuleEnv, w: &[u8], k: usize| w == env.vm.string(env.string(k)[0] as i32);
        env.call(0, &[s])?;
        let first = env.call(1, &[arg(0.0)])?;
        if !Vm::truth(env.call(2, &[first, tag])?[0]) {
            return Ok(Some(arg(0.0)));
        }
        // `argv(0)` read again for each name tested, as in the QuakeC
        // (each a temporary string).
        let is = |env: &mut RuleEnv, k: usize| -> anyhow::Result<bool> {
            let w = word(env)?;
            Ok(named(env, &w, k))
        };
        let argc = f32::from_bits(env.call(0, &[s])?[0]);
        if argc < 2.0 && (is(env, 0)? || is(env, 1)? || is(env, 2)? || is(env, 3)?) {
            return Ok(Some(arg(0.0)));
        }
        // The words after the first, as written.
        let rest = |env: &mut RuleEnv, s: [u32; 3]| -> anyhow::Result<[u32; 3]> {
            let from = env.call(3, &[arg(1.0)])?;
            let end = f32::from_bits(env.call(4, &[arg(-1.0)])?[0]);
            let again = f32::from_bits(env.call(3, &[arg(1.0)])?[0]);
            env.call(5, &[s, from, arg(end - again)])
        };
        if is(env, 0)? {
            let map = rest(env, s)?;
            let head = env.string(4);
            s = env.call(6, &[head, map])?;
            env.call(0, &[s])?;
        }
        if is(env, 1)? {
            let map = rest(env, s)?;
            let map = env.call(7, &[map, ent(e)])?;
            if !Vm::truth(map[0]) {
                return Ok(Some(arg(0.0)));
            }
            let head = env.string(4);
            s = env.call(6, &[head, map])?;
            env.call(0, &[s])?;
        }
        if is(env, 2)? || is(env, 3)? {
            let victim = env.call(8, &[s, tag, ent(e)])?[0];
            if !Vm::truth(victim) {
                return Ok(Some(arg(0.0)));
            }
            env.set_global(0, env.global(2));
            let name = env.field(victim, 0)?;
            let (red, open, close) = (env.string(5), env.string(6), env.string(7));
            let display = env.call(6, &[red, s, open, [name, 0, 0], close, [env.global(3), 0, 0]])?;
            env.set_global(1, display[0]);
            return Ok(Some(arg(1.0)));
        }
        env.set_global(0, s[0]);
        let red = env.string(5);
        let display = env.call(6, &[red, s])?;
        let display = env.call(9, &[display])?;
        env.set_global(1, display[0]);
        Ok(Some(arg(1.0)))
    }),
};

/// `vote_kick_victim_get(s, tag, e)`: the client a `kick` or `kickban`
/// command `s` names (as `status` numbers them), its reason (the words
/// after it) in `vote_kick_victim_reason` and the command to run in
/// `vote_kick_victim_newcommand` (`kick # N` or `kickban # N` with
/// `g_ban_default_bantime` and `g_ban_default_masksize`, then who asked
/// and why, escaped unless safe for a cvar). A leading `~` in the
/// reason, or any vote but a master's (`tag` `vdo`) or a master's
/// without a reason, marks it `~`. No client: `e` told the usage, the
/// world returned.
pub(super) const VOTE_KICK_VICTIM_GET: Rule = Rule {
    function: "vote_kick_victim_get",
    cvar: "sv_rust_vote",
    code: 0x69235826464c560b,
    parms: &[1, 1, 1],
    returns: 1,
    fields: &["netname"],
    globals: &["client_entity_from_argv_firsttoken", "vote_kick_victim_reason", "vote_kick_victim_newcommand"],
    calls: &[
        "tokenize_console",
        "client_entity_from_argv",
        "argv_start_index",
        "argv_end_index",
        "vm_substring",
        "vm_strlen",
        "vm_strdecolorize",
        "vm_strcat",
        "cvar_value_issafe",
        "uri_escape",
        "argv",
        "vm_num_for_edict",
        "vm_ftos",
        "cvar_string",
        "cmd_print_to",
    ],
    strings: &[
        "",
        "vdo",
        "~",
        "player ",
        "console vote",
        ": ",
        " # ",
        "kickban",
        "g_ban_default_bantime",
        "g_ban_default_masksize",
        " ",
        "kick",
        "Usage: ",
        " #playernumber (as in \"status\")\n",
    ],
    run: RuleRun::Acts(|env, a| {
        let (s, tag, e) = (a[0], a[1], a[2][0]);
        let text = |env: &RuleEnv, v: [u32; 3]| env.vm.string(v[0] as i32).to_vec();
        let argc = env.call(0, &[s])?;
        let victim = env.call(1, &[argc, arg(1.0)])?[0];
        if !Vm::truth(victim) {
            let first = env.call(10, &[arg(0.0)])?;
            let (head, space, tail) = (env.string(12), env.string(10), env.string(13));
            let usage = env.call(7, &[head, tag, space, first, tail])?;
            env.call(14, &[ent(e), usage])?;
            return Ok(Some([0; 3]));
        }
        let token = env.global_float(0);
        let reason = if token < f32::from_bits(argc[0]) {
            let from = env.call(2, &[arg(token)])?;
            let end = f32::from_bits(env.call(3, &[arg(-1.0)])?[0]);
            let again = f32::from_bits(env.call(2, &[arg(token)])?[0]);
            env.call(4, &[s, from, arg(end - again)])?
        } else {
            env.string(0)
        };
        env.set_global(1, reason[0]);
        let mut who = env.string(0);
        if text(env, tag) != text(env, env.string(1)) || text(env, [env.global(1), 0, 0]).is_empty() {
            who = env.string(2);
        }
        let head = env.call(4, &[[env.global(1), 0, 0], arg(0.0), arg(1.0)])?;
        if text(env, head) == b"~" {
            who = env.string(2);
            let reason = [env.global(1), 0, 0];
            let length = f32::from_bits(env.call(5, &[reason])?[0]);
            let rest = env.call(4, &[[env.global(1), 0, 0], arg(1.0), arg(length - 1.0)])?;
            env.set_global(1, rest[0]);
        }
        if Vm::truth(e) {
            let name = env.field(e, 0)?;
            let name = env.call(6, &[[name, 0, 0]])?;
            let player = env.string(3);
            who = env.call(7, &[who, player, name])?;
        } else {
            let console = env.string(4);
            who = env.call(7, &[who, console])?;
        }
        if !text(env, [env.global(1), 0, 0]).is_empty() {
            let reason = env.call(6, &[[env.global(1), 0, 0]])?;
            let colon = env.string(5);
            who = env.call(7, &[who, colon, reason])?;
        }
        if !Vm::truth(env.call(8, &[who])?[0]) {
            who = env.call(9, &[who])?;
        }
        let command = env.call(10, &[arg(0.0)])?;
        let number = env.call(11, &[ent(victim)])?;
        let number = env.call(12, &[number])?;
        let mark = env.string(6);
        let line = env.call(7, &[command, mark, number])?;
        env.set_global(2, line[0]);
        let space = env.string(10);
        let first = env.call(10, &[arg(0.0)])?;
        if text(env, first) == b"kickban" {
            let name = env.string(8);
            let time = env.call(13, &[name])?;
            let name = env.string(9);
            let mask = env.call(13, &[name])?;
            let line = env.call(7, &[[env.global(2), 0, 0], space, time, space, mask, space, who])?;
            env.set_global(2, line[0]);
            return Ok(Some(ent(victim)));
        }
        let first = env.call(10, &[arg(0.0)])?;
        if text(env, first) == b"kick" {
            let line = env.call(7, &[[env.global(2), 0, 0], space, who])?;
            env.set_global(2, line[0]);
        }
        Ok(Some(ent(victim)))
    }),
};

/// `vote_init`, as the map starts: the vote's announcer sounds from
/// `sv_announcer_extra_vote_now`, `_failed` and `_passed` (kept, the
/// previous ones freed), precached.
pub(super) const VOTE_INIT: Rule = Rule {
    function: "vote_init",
    cvar: "sv_rust_vote",
    code: 0xed9527ac96b0ed37,
    parms: &[],
    returns: 0,
    fields: &[],
    globals: &["sv_announcer_extra_vote_now", "sv_announcer_extra_vote_failed", "sv_announcer_extra_vote_passed"],
    calls: &["str_unzone_ifneeded", "cvar_string_zone_ifneeded", "precache_sound"],
    strings: &["sv_announcer_extra_vote_now", "sv_announcer_extra_vote_failed", "sv_announcer_extra_vote_passed"],
    run: RuleRun::Acts(|env, _| {
        for k in 0..3 {
            env.call(0, &[[env.global(k), 0, 0]])?;
            let name = env.string(k);
            let sound = env.call(1, &[name])?;
            env.set_global(k, sound[0]);
        }
        for k in 0..3 {
            env.call(2, &[[env.global(k), 0, 0]])?;
        }
        Ok(Some([env.vm.globals[0]; 3]))
    }),
};

/// `vote_help(e)`: how to vote, told to `e`: the commands, those
/// disabled (calling without `sv_vote_call`, master votes without
/// `sv_vote_master`, logins without `sv_vote_master_password`), how
/// long a vote lasts (`sv_vote_timeout`) and what may be voted
/// (`sv_vote_commands`).
pub(super) const VOTE_HELP: Rule = Rule {
    function: "vote_help",
    cvar: "sv_rust_vote",
    code: 0xbfa319d0861e776f,
    parms: &[1],
    returns: 0,
    fields: &[],
    globals: &[],
    calls: &["cvar", "cvar_string", "cmd_print_to", "vm_strcat"],
    strings: &[
        "",
        "sv_vote_master",
        "sv_vote_master_password",
        "sv_vote_call",
        "sv_vote_timeout",
        "sv_vote_commands",
        " ^1(disabled)",
        "^7You can use voting with \"^2cmd vote help^7\" \"^2cmd vote status^7\" \"^2cmd vote call ^3COMMAND ARGUMENTS^7\" \"^2cmd vote stop^7\" \"^2cmd vote master^7\" \"^2cmd vote login^7\" \"^2cmd vote do ^3COMMAND ARGUMENTS^7\" \"^2cmd vote yes^7\" \"^2cmd vote no^7\" \"^2cmd vote abstain^7\" \"^2cmd vote dontcare^7\".",
        "^7Or if your version is up to date you can use these aliases \"^2vhelp^7\" \"^2vstatus^7\" \"^2vcall ^3COMMAND ARGUMENTS^7\" \"^2vstop^7\" \"^2vmaster^7\" \"^2vlogin^7\" \"^2vdo ^3COMMAND ARGUMENTS^7\" \"^2vyes^7\" \"^2vno^7\" \"^2abstain^7\" \"^2vdontcare^7\".",
        "^7\"^2help^7\" shows this info.",
        "^7\"^2status^7\" shows if there is a vote called and who called it.",
        "^7\"^2call^7\" is used to call a vote. See the list of allowed commands.",
        "^7\"^2stop^7\" can be used by the vote caller or an admin to stop a vote and maybe correct it.",
        "^7\"^2master^7\" call a vote to become master who can execute commands without a vote",
        "^7\"^2login^7\" login to become master who can execute commands without a vote.",
        "^7\"^2do^7\" executes a command if you are a master. See the list of allowed commands.",
        "^7\"^2yes^7\", \"^2no^7\", \"^2abstain^7\" and \"^2dontcare^7\" to make your vote.",
        "^7If enough of the players vote yes the vote is accepted.",
        "^7If enough of the players vote no the vote is rejected.",
        "^7If neither the vote will timeout after ",
        "^7 seconds.",
        "^7You can call a vote for or execute these commands:",
        "^7 and maybe further ^3arguments^7",
        "^3",
        "^7",
    ],
    run: RuleRun::Acts(|env, a| {
        // Strings: 0-5 empty and cvar names, 6 disabled, 7-22 the lines,
        // 23 yellow, 24 white.
        let e = a[0][0];
        let disabled = |env: &mut RuleEnv, off: bool| if off { env.string(6) } else { env.string(0) };
        let name = env.string(1);
        let master = f32::from_bits(env.call(0, &[name])?[0]);
        let master = disabled(env, !Vm::truth(master.to_bits()));
        let name = env.string(2);
        let password = env.call(1, &[name])?;
        let login = disabled(env, env.vm.string(password[0] as i32).is_empty());
        let name = env.string(3);
        let call = f32::from_bits(env.call(0, &[name])?[0]);
        let call = disabled(env, !Vm::truth(call.to_bits()));
        let say = |env: &mut RuleEnv, text: [u32; 3]| -> anyhow::Result<()> {
            env.call(2, &[ent(e), text])?;
            Ok(())
        };
        let line = |env: &mut RuleEnv, k: usize| -> anyhow::Result<()> {
            let text = env.string(k);
            say(env, text)
        };
        let with = |env: &mut RuleEnv, k: usize, middle: [u32; 3], tail: usize| -> anyhow::Result<()> {
            let (head, tail) = (env.string(k), env.string(tail));
            let text = env.call(3, &[head, middle, tail])?;
            say(env, text)
        };
        for k in 7..11 {
            line(env, k)?;
        }
        with(env, 11, call, 24)?;
        line(env, 12)?;
        with(env, 13, master, 24)?;
        with(env, 14, login, 24)?;
        for k in 15..19 {
            line(env, k)?;
        }
        let name = env.string(4);
        let timeout = env.call(1, &[name])?;
        with(env, 19, timeout, 20)?;
        line(env, 21)?;
        let name = env.string(5);
        let commands = env.call(1, &[name])?;
        let (head, tail) = (env.string(23), env.string(22));
        let text = env.call(3, &[head, commands, tail])?;
        say(env, text)?;
        Ok(Some([env.vm.globals[0]; 3]))
    }),
};
