//! The players' bodies at map load (`player_body_init`,
//! `server/player/body.qc`): which models are allowed or forced, per
//! team, colours and brightness, the models loaded. Switched by
//! `sv_rust_player_body`.

use super::arg;
use crate::vm::{Rule, RuleEnv, RuleRun, Vm};

const GLOBALS: &[&str] = &[
    "g_player_allowed_models",
    "g_player_allowed_models_red",
    "g_player_allowed_models_blue",
    "g_player_allowed_models_yellow",
    "g_player_allowed_models_pink",
    "g_player_disabled_models",
    "g_player_forcecolor",
    "g_player_forcecolor_red",
    "g_player_forcecolor_blue",
    "g_player_forcecolor_yellow",
    "g_player_forcecolor_pink",
    "g_player_brightness",
    "player_body_init_done",
    "player_body_cmd_client_handle_next",
    "plugin_chain_cmd_client_handle",
    "player_body_gamemenu_add_items_next",
    "plugin_chain_gamemenu_send",
];
/// The allowed models' globals: all, red, blue, yellow, pink, then the
/// disabled ones (0 to 5); the forced colours' (6 to 10).
const G_ALLOWED: usize = 0;
const G_RED: usize = 1;
const G_BLUE: usize = 2;
const G_YELLOW: usize = 3;
const G_PINK: usize = 4;
const G_FORCECOLOR: usize = 6;
const G_BRIGHTNESS: usize = 11;
const G_INIT_DONE: usize = 12;
const G_CMD_NEXT: usize = 13;
const G_CMD_CHAIN: usize = 14;
const G_MENU_NEXT: usize = 15;
const G_MENU_CHAIN: usize = 16;

const CALLS: &[&str] = &[
    "str_unzone_ifneeded",
    "cvar_string_zone_ifneeded",
    "cvar_string",
    "cvar",
    "vm_strcat",
    "vm_ftos",
    "str_zone_ifneeded",
    "player_body_all_models_allowed",
    "player_body_find_models",
    "print",
    "player_body_precache_all_models",
    "player_body_precache",
    "player_body_cmd_client_handle",
    "player_body_gamemenu_add_items",
];
const F_UNZONE: usize = 0;
const F_CVAR_STRING_ZONE: usize = 1;
const F_CVAR_STRING: usize = 2;
const F_CVAR: usize = 3;
const F_STRCAT: usize = 4;
const F_FTOS: usize = 5;
const F_ZONE: usize = 6;
const F_ALL_ALLOWED: usize = 7;
const F_FIND_MODELS: usize = 8;
const F_PRINT: usize = 9;
const F_PRECACHE_ALL: usize = 10;
const F_PRECACHE: usize = 11;
const F_CMD_HANDLE: usize = 12;
const F_MENU_ITEMS: usize = 13;

const STRINGS: &[&str] = &[
    // 0 to 5: the allowed models' cvars, as the globals.
    "g_player_allowed_models",
    "g_player_allowed_models_red",
    "g_player_allowed_models_blue",
    "g_player_allowed_models_yellow",
    "g_player_allowed_models_pink",
    "g_player_disabled_models",
    // 6 to 10: the forced models'.
    "g_player_forcemodel",
    "g_player_forcemodel_red",
    "g_player_forcemodel_blue",
    "g_player_forcemodel_yellow",
    "g_player_forcemodel_pink",
    // 11 to 15: the forced colours'.
    "g_player_forcecolor",
    "g_player_forcecolor_red",
    "g_player_forcecolor_blue",
    "g_player_forcecolor_yellow",
    "g_player_forcecolor_pink",
    // 16 to 20: the forced skins'.
    "g_player_forceskin",
    "g_player_forceskin_red",
    "g_player_forceskin_blue",
    "g_player_forceskin_yellow",
    "g_player_forceskin_pink",
    "g_player_brightness",
    "",
    "0",
    ":",
    "Allowed player models: ",
    "\n",
    // 27 to 31: the model files' patterns.
    "models/player/*.zym",
    "models/player/*.dpm",
    "models/player/*.md3",
    "models/player/*.psk",
    "models/player/*.iqm",
];
const S_FORCEMODEL: usize = 6;
const S_FORCECOLOR: usize = 11;
const S_FORCESKIN: usize = 16;
const S_BRIGHTNESS: usize = 21;
const S_EMPTY: usize = 22;
const S_COLON: usize = 24;
const S_ALLOWED: usize = 25;
const S_NEWLINE: usize = 26;
const S_PATTERNS: usize = 27;

/// A forced colour unset (its cvar empty).
const NO_COLOR: f32 = -2.0;

pub(super) const PLAYER_BODY_INIT: Rule = Rule {
    function: "player_body_init",
    cvar: "sv_rust_player_body",
    code: 0x0e8b5f3a39591403,
    parms: &[],
    returns: 0,
    fields: &[],
    globals: GLOBALS,
    calls: CALLS,
    strings: STRINGS,
    run: RuleRun::Acts(player_body_init),
};

fn s(env: &RuleEnv, k: usize) -> [u32; 3] {
    env.string(k)
}

/// `model + (skin >= 0 ? strcat(":", ftos(skin)) : "")`, a forced
/// model with its skin, as the QuakeC concatenates it.
fn forced(env: &mut RuleEnv, model: u32, skin: f32) -> anyhow::Result<u32> {
    let suffix = if skin >= 0.0 {
        let n = env.call(F_FTOS, &[arg(skin)])?;
        env.call(F_STRCAT, &[s(env, S_COLON), n])?
    } else {
        s(env, S_EMPTY)
    };
    Ok(env.call(F_STRCAT, &[[model, 0, 0], suffix])?[0])
}

fn unset(env: &RuleEnv, text: u32) -> bool {
    let t = env.vm.string(text as i32);
    t.is_empty() || t == b"0"
}

/// `player_body_init`, at each map load: the allowed models (`all` and
/// per team) and the disabled ones read again (zoned copies), the forced
/// colours (-2 when their cvar is empty) and `g_player_brightness`. With
/// `g_player_forcemodel` (not empty nor "0"), the allowed models are
/// the forced ones with their skins (`model:skin`, a team's empty when
/// its own is unset); else when all models are allowed, every player
/// model found (`.zym`, `.dpm`, `.md3`, `.psk`, `.iqm`). Printed; then
/// every model loaded when all are allowed, else each list's. The first
/// time, its console command and game menu items join their chains.
fn player_body_init(env: &mut RuleEnv, _: &[[u32; 3]]) -> anyhow::Result<Option<[u32; 3]>> {
    for k in 0..6 {
        let old = env.global(G_ALLOWED + k);
        env.call(F_UNZONE, &[[old, 0, 0]])?;
        let v = env.call(F_CVAR_STRING_ZONE, &[s(env, k)])?[0];
        env.set_global(G_ALLOWED + k, v);
    }
    let mut models = [0u32; 5];
    for (k, m) in models.iter_mut().enumerate() {
        *m = env.call(F_CVAR_STRING, &[s(env, S_FORCEMODEL + k)])?[0];
    }
    for k in 0..5 {
        let name = s(env, S_FORCECOLOR + k);
        let text = env.call(F_CVAR_STRING, &[name])?[0];
        let v = if !env.vm.string(text as i32).is_empty() { f32::from_bits(env.call(F_CVAR, &[name])?[0]) } else { NO_COLOR };
        env.set_global_float(G_FORCECOLOR + k, v);
    }
    let mut skins = [0f32; 5];
    for (k, skin) in skins.iter_mut().enumerate() {
        *skin = f32::from_bits(env.call(F_CVAR, &[s(env, S_FORCESKIN + k)])?[0]);
    }
    let brightness = env.call(F_CVAR, &[s(env, S_BRIGHTNESS)])?[0];
    env.set_global(G_BRIGHTNESS, brightness);
    if !unset(env, models[0]) {
        for k in 0..5 {
            let old = env.global(G_ALLOWED + k);
            env.call(F_UNZONE, &[[old, 0, 0]])?;
        }
        let all = forced(env, models[0], skins[0])?;
        env.set_global(G_ALLOWED, all);
        // Blue, red, yellow, pink: the QuakeC's order.
        for (g, k) in [(G_BLUE, 2), (G_RED, 1), (G_YELLOW, 3), (G_PINK, 4)] {
            let v = if unset(env, models[k]) { s(env, S_EMPTY)[0] } else { forced(env, models[k], skins[k])? };
            env.set_global(g, v);
        }
        for k in 0..5 {
            let v = env.global(G_ALLOWED + k);
            let zoned = env.call(F_ZONE, &[[v, 0, 0]])?[0];
            env.set_global(G_ALLOWED + k, zoned);
        }
    } else if Vm::truth(env.call(F_ALL_ALLOWED, &[[env.global(G_ALLOWED), 0, 0]])?[0]) {
        let mut list = env.call(F_FIND_MODELS, &[s(env, S_PATTERNS)])?[0];
        env.set_global(G_ALLOWED, list);
        for k in 1..5 {
            let found = env.call(F_FIND_MODELS, &[s(env, S_PATTERNS + k)])?;
            list = env.call(F_STRCAT, &[[env.global(G_ALLOWED), 0, 0], found])?[0];
            if k < 4 {
                env.set_global(G_ALLOWED, list);
            }
        }
        let zoned = env.call(F_ZONE, &[[list, 0, 0]])?[0];
        env.set_global(G_ALLOWED, zoned);
    }
    let all = env.global(G_ALLOWED);
    env.call(F_PRINT, &[s(env, S_ALLOWED), [all, 0, 0], s(env, S_NEWLINE)])?;
    if Vm::truth(env.call(F_ALL_ALLOWED, &[[env.global(G_ALLOWED), 0, 0]])?[0]) {
        for k in 0..5 {
            env.call(F_PRECACHE_ALL, &[s(env, S_PATTERNS + k)])?;
        }
    } else {
        for k in 0..5 {
            let list = env.global(G_ALLOWED + k);
            env.call(F_PRECACHE, &[[list, 0, 0]])?;
        }
    }
    if env.global_true(G_INIT_DONE) {
        return Ok(Some([env.vm.globals[0]; 3]));
    }
    let chain = env.global(G_CMD_CHAIN);
    env.set_global(G_CMD_NEXT, chain);
    let f = env.function(F_CMD_HANDLE);
    env.set_global(G_CMD_CHAIN, f);
    let chain = env.global(G_MENU_CHAIN);
    env.set_global(G_MENU_NEXT, chain);
    let f = env.function(F_MENU_ITEMS);
    env.set_global(G_MENU_CHAIN, f);
    env.set_global_float(G_INIT_DONE, 1.0);
    Ok(Some([env.vm.globals[0]; 3]))
}
