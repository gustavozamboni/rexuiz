//! Hints (`server/hint.qc`) behind `sv_rust_hints`, progress bars
//! (`server/progressbar.qc`) behind `sv_rust_progress_bars`, and the war
//! fog (`server/warfog.qc`) behind `sv_rust_warfog`.
//!
//! Compatibility kept from the QuakeC as compiled:
//! - texts compared with `==` compare their contents (`EQ_S`);
//! - `(team_teams && plr.team == viewer.team) || plugin_player_is_carrier(plr)`
//!   calls the carrier check only when the first part is false;
//! - a null function in a plugin chain, or a write to the world, stops
//!   the QuakeC with its error: those cases stay with it.

use super::{arg, ent, qdiv, vec3};
use crate::vm::{Rule, RuleEnv, RuleRun, Vm};
use rexuiz_game::quakec::{bitand, sub};

/// A void function's result: the return slot left as it is.
fn void(env: &RuleEnv) -> anyhow::Result<Option<[u32; 3]>> {
    Ok(Some([env.vm.globals[0]; 3]))
}

/// A float result of a call.
fn f(v: [u32; 3]) -> f32 {
    f32::from_bits(v[0])
}

/// The text of a string reference.
fn text<'a>(env: &'a RuleEnv, s: u32) -> &'a [u8] {
    env.vm.string(s as i32)
}

/// `NET_TE_CSQC_HINT`, `NET_CSQC_PROGRESSBAR`.
const NET_TE_CSQC_HINT: f32 = 117.0;
const NET_CSQC_PROGRESSBAR: f32 = 19.0;

/// The `_hint<n>` cvar's name (`strcat("_hint", ftos(n))`), `strcat`
/// and `ftos` at the given places of `calls`, `"_hint"` the first of
/// `strings`.
fn hint_cvar(env: &mut RuleEnv, strcat: usize, ftos: usize, n: f32) -> anyhow::Result<[u32; 3]> {
    let number = env.call(ftos, &[arg(n)])?;
    env.call(strcat, &[env.string(0), number])
}

/// `void(string hint) hint_add`: a hint kept in the next `_hint<n>`
/// cvar (registered, then set), unless there are 100 already or the same
/// text is kept.
pub(super) const HINT_ADD: Rule = Rule {
    function: "hint_add",
    cvar: "sv_rust_hints",
    code: 0x7dedd3b24305864,
    parms: &[1],
    returns: 0,
    fields: &[],
    globals: &["hint_count"],
    calls: &["vm_ftos", "vm_strcat", "cvar_string", "registercvar", "cvar_set"],
    strings: &["_hint"],
    run: RuleRun::Acts(|env, a| {
        let hint = a[0][0];
        if env.global_float(0) >= 100.0 {
            return void(env);
        }
        let mut i = 0.0f32;
        while i < env.global_float(0) {
            let name = hint_cvar(env, 1, 0, i)?;
            let value = env.call(2, &[name])?[0];
            if text(env, value) == text(env, hint) {
                return void(env);
            }
            i += 1.0;
        }
        let name = hint_cvar(env, 1, 0, env.global_float(0))?;
        env.call(3, &[name, [hint, 0, 0]])?;
        env.call(4, &[name, [hint, 0, 0]])?;
        env.set_global_float(0, env.global_float(0) + 1.0);
        void(env)
    }),
};

/// `void(float n, float p) hint_send`: hint `n` (the last one below 0,
/// the first one past the last) to `self` (`NET_TE_CSQC_HINT`: `p`, its
/// number and text); without hints, hint 0 saying there are none.
pub(super) const HINT_SEND: Rule = Rule {
    function: "hint_send",
    cvar: "sv_rust_hints",
    code: 0xc45060ecf53f3518,
    parms: &[1, 1],
    returns: 0,
    fields: &[],
    globals: &["self", "msg_entity", "hint_count", "MSG_ONE", "SVC_TEMPENTITY"],
    calls: &["vm_WriteByte", "vm_WriteString", "vm_ftos", "vm_strcat", "cvar_string"],
    strings: &["_hint", "This game mode not have any hints."],
    run: RuleRun::Acts(|env, a| {
        let (mut n, p) = (f32::from_bits(a[0][0]), a[1]);
        env.set_global(1, env.global(0));
        let one = [env.global(3), 0, 0];
        let head = |env: &mut RuleEnv| -> anyhow::Result<()> {
            env.call(0, &[one, [env.global(4), 0, 0]])?;
            env.call(0, &[one, arg(NET_TE_CSQC_HINT)])?;
            env.call(0, &[one, p])?;
            Ok(())
        };
        if env.global_float(2) <= 0.0 {
            head(env)?;
            env.call(0, &[one, arg(0.0)])?;
            env.call(1, &[one, env.string(1)])?;
            return void(env);
        }
        if n < 0.0 {
            n = env.global_float(2) - 1.0;
        }
        if n >= env.global_float(2) {
            n = 0.0;
        }
        let name = hint_cvar(env, 3, 2, n)?;
        let s = env.call(4, &[name])?;
        head(env)?;
        env.call(0, &[one, arg(n)])?;
        env.call(1, &[one, s])?;
        void(env)
    }),
};

/// `void hint_gamemenu_send(void(string item, string cmd) item_add)`:
/// the game menu's "Hints" item (`cmd hint 0;`), then the next plugin's
/// items.
pub(super) const HINT_GAMEMENU_SEND: Rule = Rule {
    function: "hint_gamemenu_send",
    cvar: "sv_rust_hints",
    code: 0xe15cc1053d1896b4,
    parms: &[1],
    returns: 0,
    fields: &[],
    globals: &["hint_gamemenu_send_next"],
    calls: &[],
    strings: &["Hints", "cmd hint 0;"],
    run: RuleRun::Acts(|env, a| {
        let (item_add, next) = (a[0][0], env.global(0));
        if item_add == 0 || next == 0 {
            return Ok(None);
        }
        env.call_function(item_add as usize, &[env.string(0), env.string(1)])?;
        let next = env.global(0);
        env.call_function(next as usize, &[[item_add, 0, 0]])?;
        void(env)
    }),
};

/// `void(void) hint_client_connect_real`: a random hint to a client who
/// connects, with `sv_hints` above 1; then the next plugin's connect.
pub(super) const HINT_CLIENT_CONNECT_REAL: Rule = Rule {
    function: "hint_client_connect_real",
    cvar: "sv_rust_hints",
    code: 0x602ef67b216ce0b4,
    parms: &[],
    returns: 0,
    fields: &[],
    globals: &["hint_count", "sv_hints", "hint_client_connect_real_next"],
    calls: &["random", "floor", "hint_send"],
    strings: &[],
    run: RuleRun::Acts(|env, _| {
        if env.global(2) == 0 {
            return Ok(None);
        }
        if env.global_float(0) > 0.0 && env.global_float(1) > 1.0 {
            let r = f(env.call(0, &[])?) * env.global_float(0);
            let n = env.call(1, &[arg(r)])?;
            env.call(2, &[n, arg(0.0)])?;
        }
        let next = env.global(2);
        env.call_function(next as usize, &[])?;
        void(env)
    }),
};

/// `float(string cmd, float tokens) hint_ClientCommandHandle`: the
/// client command `hint <n>` sends hint `n` (returns 1); other commands
/// go to the next plugin (its result returned).
pub(super) const HINT_CLIENTCOMMANDHANDLE: Rule = Rule {
    function: "hint_ClientCommandHandle",
    cvar: "sv_rust_hints",
    code: 0xe0f8686aa8d89223,
    parms: &[1, 1],
    returns: 1,
    fields: &[],
    globals: &["hint_ClientCommandHandle_next"],
    calls: &["argv", "vm_stof", "hint_send"],
    strings: &["hint"],
    run: RuleRun::Acts(|env, a| {
        let (cmd, tokens) = (a[0][0], f32::from_bits(a[1][0]));
        if text(env, cmd) == text(env, env.string(0)[0]) && tokens == 2.0 {
            let word = env.call(0, &[arg(1.0)])?;
            let n = env.call(1, &[word])?;
            env.call(2, &[n, arg(1.0)])?;
            return Ok(Some(arg(1.0)));
        }
        let next = env.global(0);
        if next == 0 {
            return Ok(None);
        }
        let r = env.call_function(next as usize, &[[cmd, 0, 0], a[1]])?;
        Ok(Some(r))
    }),
};

/// `void(void) hint_init`: `sv_hints` cached; the hints' connect, game
/// menu and client command handlers put first in their plugin chains.
pub(super) const HINT_INIT: Rule = Rule {
    function: "hint_init",
    cvar: "sv_rust_hints",
    code: 0x335be2dd83541f68,
    parms: &[],
    returns: 0,
    fields: &[],
    globals: &["sv_hints", "plugin_chain_client_connect_real", "hint_client_connect_real_next", "plugin_chain_gamemenu_send", "hint_gamemenu_send_next", "plugin_chain_cmd_client_handle", "hint_ClientCommandHandle_next"],
    calls: &["cvar", "hint_client_connect_real", "hint_gamemenu_send", "hint_ClientCommandHandle"],
    strings: &["sv_hints"],
    run: RuleRun::Acts(|env, _| {
        let v = env.call(0, &[env.string(0)])?;
        env.set_global(0, v[0]);
        for (chain, next, own) in [(1, 2, 1), (3, 4, 2), (5, 6, 3)] {
            env.set_global(next, env.global(chain));
            env.set_global(chain, env.function(own));
        }
        void(env)
    }),
};

/// `float(void) progressbar_customize`: a player's progress bar is sent
/// to whom views through that player's camera (the player included).
pub(super) const PROGRESSBAR_CUSTOMIZE: Rule = Rule {
    function: "progressbar_customize",
    cvar: "sv_rust_progress_bars",
    code: 0xda14bc90efbc60c1,
    parms: &[],
    returns: 1,
    fields: &["clientcamera", "owner"],
    globals: &["self", "other"],
    calls: &[],
    strings: &[],
    run: RuleRun::Acts(|env, _| {
        let same = env.field(env.global(1), 0)? == env.field(env.global(0), 1)?;
        Ok(Some(arg(if same { 1.0 } else { 0.0 })))
    }),
};

/// `float(entity to, float sf) progressbar_send`: a progress bar to a
/// client (`NET_CSQC_PROGRESSBAR`): its flags (low 7 bits), its value in
/// percent (rounded), its name with flag 2. Returns 1.
pub(super) const PROGRESSBAR_SEND: Rule = Rule {
    function: "progressbar_send",
    cvar: "sv_rust_progress_bars",
    code: 0x1b9efc51bf20fe83,
    parms: &[1, 1],
    returns: 1,
    fields: &["cnt", "netname"],
    globals: &["self", "MSG_ENTITY"],
    calls: &["vm_WriteByte", "rint", "vm_WriteString"],
    strings: &[],
    run: RuleRun::Acts(|env, a| {
        let msg = [env.global(1), 0, 0];
        env.call(0, &[msg, arg(NET_CSQC_PROGRESSBAR)])?;
        let sf = bitand(f32::from_bits(a[1][0]), 127);
        env.call(0, &[msg, arg(sf)])?;
        let percent = env.call(1, &[arg(env.field_float(env.global(0), 0)? * 100.0)])?;
        env.call(0, &[msg, percent])?;
        if bitand(sf, 2) != 0.0 {
            let name = env.field(env.global(0), 1)?;
            env.call(2, &[msg, [name, 0, 0]])?;
        }
        Ok(Some(arg(1.0)))
    }),
};

/// `entity(string name, entity plr) progressbar_create`: a new progress
/// bar named `name`, sent by [`PROGRESSBAR_SEND`], only to `plr`'s
/// viewers when `plr` is given; its owner `plr`. Returns it.
pub(super) const PROGRESSBAR_CREATE: Rule = Rule {
    function: "progressbar_create",
    cvar: "sv_rust_progress_bars",
    code: 0x9faad2c8b4b8ac8d,
    parms: &[1, 1],
    returns: 1,
    fields: &["netname", "customizeentityforclient", "owner"],
    globals: &[],
    calls: &["spawn", "net_link_entity", "progressbar_send", "progressbar_customize"],
    strings: &[],
    run: RuleRun::Acts(|env, a| {
        let (name, plr) = (a[0][0], a[1][0]);
        let e = env.call(0, &[])?[0];
        env.call(1, &[ent(e), arg(0.0), arg(0.0), [env.function(2), 0, 0]])?;
        env.set_field(e, 0, name)?;
        if Vm::truth(plr) {
            env.set_field(e, 1, env.function(3))?;
        }
        env.set_field(e, 2, plr)?;
        Ok(Some([e, 0, 0]))
    }),
};

/// `void(entity pb, float value) progressbar_set`: the bar's value,
/// bounded to 0..1, sent again.
pub(super) const PROGRESSBAR_SET: Rule = Rule {
    function: "progressbar_set",
    cvar: "sv_rust_progress_bars",
    code: 0x13126ebeea50d890,
    parms: &[1, 1],
    returns: 0,
    fields: &["cnt", "SendFlags"],
    globals: &[],
    calls: &["bound"],
    strings: &[],
    run: RuleRun::Acts(|env, a| {
        let pb = a[0][0];
        if pb == 0 {
            return Ok(None);
        }
        let v = env.call(0, &[arg(0.0), a[1], arg(1.0)])?;
        env.set_field(pb, 0, v[0])?;
        env.set_field_float(pb, 1, 1.0)?;
        void(env)
    }),
};

/// `void(void) progressbar_think_remove`: the bar removed at its next
/// think (`stdproc_remove` now).
pub(super) const PROGRESSBAR_THINK_REMOVE: Rule = Rule {
    function: "progressbar_think_remove",
    cvar: "sv_rust_progress_bars",
    code: 0x41d0f5033213f2b,
    parms: &[],
    returns: 0,
    fields: &["think", "nextthink"],
    globals: &["self", "time"],
    calls: &["stdproc_remove"],
    strings: &[],
    run: RuleRun::Acts(|env, _| {
        let me = env.global(0);
        env.set_field(me, 0, env.function(0))?;
        env.set_field(me, 1, env.global(1))?;
        void(env)
    }),
};

/// `void(entity pb) progressbar_remove`: the bar sent once more, then
/// removed ([`PROGRESSBAR_THINK_REMOVE`] now).
pub(super) const PROGRESSBAR_REMOVE: Rule = Rule {
    function: "progressbar_remove",
    cvar: "sv_rust_progress_bars",
    code: 0xa010d82087247266,
    parms: &[1],
    returns: 0,
    fields: &["SendFlags", "think", "nextthink"],
    globals: &["time"],
    calls: &["progressbar_think_remove"],
    strings: &[],
    run: RuleRun::Acts(|env, a| {
        let pb = a[0][0];
        if pb == 0 {
            return Ok(None);
        }
        env.set_field_float(pb, 0, 1.0)?;
        env.set_field(pb, 1, env.function(0))?;
        env.set_field(pb, 2, env.global(0))?;
        void(env)
    }),
};

/// `float(entity plr, entity viewer, float dalpha)
/// warfog_player_alpha_mod`: a visible player fades in the war fog
/// between `g_warfog - g_warfog_fade_distance` and `g_warfog` from the
/// viewer (half as much for a team mate or a carrier); then the next
/// plugin's change (its result returned).
pub(super) const WARFOG_PLAYER_ALPHA_MOD: Rule = Rule {
    function: "warfog_player_alpha_mod",
    cvar: "sv_rust_warfog",
    code: 0x9c55f0945e7a1ba1,
    parms: &[1, 1, 1],
    returns: 1,
    fields: &["origin", "team"],
    globals: &["g_warfog", "g_warfog_fade_distance", "team_teams", "warfog_player_alpha_mod_next"],
    calls: &["vlen", "min", "plugin_player_is_carrier"],
    strings: &[],
    run: RuleRun::Acts(|env, a| {
        let (plr, viewer) = (a[0][0], a[1][0]);
        let mut dalpha = f32::from_bits(a[2][0]);
        if env.global(3) == 0 {
            return Ok(None);
        }
        if dalpha > 0.0 {
            let d = f(env.call(0, &[vec3(sub(env.field_vec(plr, 0)?, env.field_vec(viewer, 0)?))])?);
            let fade_start = env.global_float(0) - env.global_float(1);
            if d > fade_start {
                let part = qdiv(d - fade_start, env.global_float(1));
                let mut fog = 1.0 - f(env.call(1, &[arg(part), arg(1.0)])?);
                let mates = Vm::truth(env.global(2)) && env.field_float(plr, 1)? == env.field_float(viewer, 1)?;
                if mates || Vm::truth(env.call(2, &[ent(plr)])?[0]) {
                    fog = 0.5 + 0.5 * fog;
                }
                dalpha *= fog;
            }
        }
        let next = env.global(3);
        let r = env.call_function(next as usize, &[ent(plr), ent(viewer), arg(dalpha)])?;
        Ok(Some(r))
    }),
};

/// `void(void) warfog_init`: with `g_warfog` above 0, the fog's cvars
/// cached (its fade distance at least 1), its alpha change put first in
/// its plugin chain, and the clients' fog `0.5 r g b alpha distance`.
pub(super) const WARFOG_INIT: Rule = Rule {
    function: "warfog_init",
    cvar: "sv_rust_warfog",
    code: 0x931a64f5f74543c,
    parms: &[],
    returns: 0,
    fields: &[],
    globals: &["g_warfog", "g_warfog_fade_distance", "g_warfog_r", "g_warfog_g", "g_warfog_b", "g_warfog_alpha", "plugin_chain_player_alpha_mod", "warfog_player_alpha_mod_next", "client_fog"],
    calls: &["cvar", "max", "vm_ftos", "vm_strcat", "str_zone_ifneeded", "warfog_player_alpha_mod"],
    strings: &["g_warfog", "g_warfog_fade_distance", "g_warfog_r", "g_warfog_g", "g_warfog_b", "g_warfog_alpha", "0.5 ", " "],
    run: RuleRun::Acts(|env, _| {
        let v = env.call(0, &[env.string(0)])?;
        env.set_global(0, v[0]);
        if env.global_float(0) <= 0.0 {
            return void(env);
        }
        for k in 1..6 {
            let v = env.call(0, &[env.string(k)])?;
            env.set_global(k, v[0]);
        }
        let fade = env.call(1, &[arg(1.0), [env.global(1), 0, 0]])?;
        env.set_global(1, fade[0]);
        env.set_global(7, env.global(6));
        env.set_global(6, env.function(5));
        let parts = [2, 3, 4, 5].map(|k| env.global(k));
        let mut words = Vec::new();
        for x in parts {
            words.push(env.call(2, &[[x, 0, 0]])?);
        }
        let space = env.string(7);
        let fog = env.call(3, &[words[0], space, words[1], space, words[2], space, words[3]])?;
        let distance = env.call(2, &[[env.global(0), 0, 0]])?;
        let all = env.call(3, &[env.string(6), fog, space, distance])?;
        let kept = env.call(4, &[all])?;
        env.set_global(8, kept[0]);
        void(env)
    }),
};
