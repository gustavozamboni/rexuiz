//! The players' bodies (`server/player/body.qc`): at map load
//! (`player_body_init`), which models are allowed or forced, per team,
//! colours and brightness, the models loaded; then each player's model,
//! allowed models and skins, and species (`lod`). Switched by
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

/// A player's body model and its parts (`player_body_setup_lod`,
/// `player_body_model_list_allowed`, `server/player/body.qc`), switched
/// by `sv_rust_player_body` too.
pub(super) mod lod {
    use super::super::{arg, ent};
    use crate::vm::{Rule, RuleEnv, RuleRun, Vm};

    const FIELDS: &[&str] = &[
        "flags",
        "classname",
        "body",
        "playermodel",
        "modelindex_lod0",
        "modelindex_lod1",
        "modelindex_lod2",
        "modelindex",
        "weaponentity",
        "exteriorweaponentity",
        "owner",
        "customizeentityforclient",
        "colormap",
        "anim_idle",
    ];
    const FLAGS: usize = 0;
    const CLASSNAME: usize = 1;
    const BODY: usize = 2;
    const PLAYERMODEL: usize = 3;
    const LOD0: usize = 4;
    const LOD1: usize = 5;
    const LOD2: usize = 6;
    const MODELINDEX: usize = 7;
    const WEAPONENTITY: usize = 8;
    const EXTERIOR: usize = 9;
    const OWNER: usize = 10;
    const CUSTOMIZE: usize = 11;
    const COLORMAP: usize = 12;
    const ANIM_IDLE: usize = 13;

    const GLOBALS: &[&str] = &["self", "client_max_count"];
    const G_SELF: usize = 0;
    const G_MAX: usize = 1;

    const CALLS: &[&str] = &[
        "nextent",
        "vm_num_for_edict",
        "player_body_copy",
        "player_body_animation_copy",
        "player_body_animation_set",
        "vm_strlen",
        "vm_substring",
        "vm_strcat",
        "file_exists",
        "setmodel",
        "spawn",
        "player_body_torso_customize",
        "setattachment",
        "remove",
        "str_unzone_ifneeded",
        "str_zone_ifneeded",
        "player_body_animation_setup",
    ];
    const F_NEXTENT: usize = 0;
    const F_NUM: usize = 1;
    const F_COPY: usize = 2;
    const F_ANIM_COPY: usize = 3;
    const F_ANIM_SET: usize = 4;
    const F_STRLEN: usize = 5;
    const F_SUBSTRING: usize = 6;
    const F_STRCAT: usize = 7;
    const F_FILE_EXISTS: usize = 8;
    const F_SETMODEL: usize = 9;
    const F_SPAWN: usize = 10;
    const F_TORSO_CUSTOMIZE: usize = 11;
    const F_SETATTACHMENT: usize = 12;
    const F_REMOVE: usize = 13;
    const F_UNZONE: usize = 14;
    const F_ZONE: usize = 15;
    const F_ANIM_SETUP: usize = 16;

    const STRINGS: &[&str] = &["_lod1", "_lod2", "_torso", "_head", "tag_torso", "tag_head"];
    const S_LOD1: usize = 0;
    const S_LOD2: usize = 1;
    const S_TORSO: usize = 2;
    const S_HEAD: usize = 3;
    const S_TAG_TORSO: usize = 4;
    const S_TAG_HEAD: usize = 5;

    /// `FLAG_CLIENT`.
    const FL_CLIENT: i32 = 8;

    fn me(env: &RuleEnv) -> u32 {
        env.global(G_SELF)
    }

    fn body(env: &RuleEnv) -> anyhow::Result<u32> {
        env.field(me(env), BODY)
    }

    /// `strcat(str_sub(m, 0, strlen(m) - 4), suffix, str_sub(m, -4, 4))`:
    /// the model's name with `suffix` before its extension, built by the
    /// same calls as the QuakeC.
    fn variant(env: &mut RuleEnv, m: [u32; 3], suffix: usize) -> anyhow::Result<[u32; 3]> {
        let len = f32::from_bits(env.call(F_STRLEN, &[m])?[0]);
        let stem = env.call(F_SUBSTRING, &[m, arg(0.0), arg(len - 4.0)])?;
        let ext = env.call(F_SUBSTRING, &[m, arg(-4.0), arg(4.0)])?;
        let s = env.string(suffix);
        env.call(F_STRCAT, &[stem, s, ext])
    }

    fn exists(env: &mut RuleEnv, s: [u32; 3]) -> anyhow::Result<bool> {
        Ok(Vm::truth(env.call(F_FILE_EXISTS, &[s])?[0]))
    }

    /// `e.k` set to a new part of the player (owned by it, customized as
    /// a torso) when unset; that part.
    fn part(env: &mut RuleEnv, e: u32, k: usize) -> anyhow::Result<u32> {
        let p = env.field(e, k)?;
        if Vm::truth(p) {
            return Ok(p);
        }
        let p = env.call(F_SPAWN, &[])?[0];
        env.set_field(e, k, p)?;
        let owner = me(env);
        env.set_field(p, OWNER, owner)?;
        let f = env.function(F_TORSO_CUSTOMIZE);
        env.set_field(p, CUSTOMIZE, f)?;
        Ok(p)
    }

    /// `e.k` removed and cleared, if set.
    fn drop_part(env: &mut RuleEnv, e: u32, k: usize) -> anyhow::Result<()> {
        let p = env.field(e, k)?;
        if Vm::truth(p) {
            env.call(F_REMOVE, &[ent(p)])?;
            env.set_field(e, k, 0)?;
        }
        Ok(())
    }

    /// `player_body_setup_lod(modelname)`: a player's body takes
    /// `modelname`. Another player's body of that model is copied (its
    /// animations too, idle again); else its level-of-detail models
    /// (`_lod1`, `_lod2` before the extension, the base model where
    /// missing, -1 kept as the QuakeC's marker in between), its torso
    /// (`_torso`, on `tag_torso`) and head (`_head`, on the torso's
    /// `tag_head`) parts when those files exist, removed otherwise; the
    /// model name zoned, its colormap reset, its animations loaded.
    pub(in super::super) const PLAYER_BODY_SETUP_LOD: Rule = Rule {
        function: "player_body_setup_lod",
        cvar: "sv_rust_player_body",
        code: 0x3ed3e63822f6a269,
        parms: &[1],
        returns: 0,
        fields: FIELDS,
        globals: GLOBALS,
        calls: CALLS,
        strings: STRINGS,
        run: RuleRun::Acts(setup_lod),
    };

    fn setup_lod(env: &mut RuleEnv, a: &[[u32; 3]]) -> anyhow::Result<Option<[u32; 3]>> {
        let m = a[0];
        let name = env.vm.string(m[0] as i32).to_vec();
        // `PLAYER_FOR_EACH`: the client slots, clients of class `player`.
        let mut pl = 0;
        loop {
            pl = env.call(F_NEXTENT, &[ent(pl)])?[0];
            if !Vm::truth(pl) || !(f32::from_bits(env.call(F_NUM, &[ent(pl)])?[0]) <= env.global_float(G_MAX)) {
                break;
            }
            if env.field_float(pl, FLAGS)? as i32 & FL_CLIENT == 0 || !env.field_is(pl, CLASSNAME, b"player")? {
                continue;
            }
            let other = env.field(pl, BODY)?;
            if !Vm::truth(other) || env.vm.string(env.field(other, PLAYERMODEL)? as i32) != name.as_slice() {
                continue;
            }
            let mine = body(env)?;
            env.call(F_COPY, &[ent(mine), ent(other), arg(1.0)])?;
            let me = me(env);
            env.call(F_ANIM_COPY, &[ent(me), ent(pl)])?;
            let me = self::me(env);
            let idle = env.field_ofs(ANIM_IDLE);
            env.call(F_ANIM_SET, &[ent(me), [idle, 0, 0], arg(1.0), arg(0.0), arg(1.0), arg(2.0)])?;
            return Ok(Some([env.vm.globals[0]; 3]));
        }
        for (suffix, lod) in [(S_LOD1, LOD1), (S_LOD2, LOD2)] {
            let s = variant(env, m, suffix)?;
            if exists(env, s)? {
                let b = body(env)?;
                env.call(F_SETMODEL, &[ent(b), s])?;
                let b = body(env)?;
                let index = env.field(b, MODELINDEX)?;
                env.set_field(b, lod, index)?;
            } else {
                let b = body(env)?;
                env.set_field_float(b, lod, -1.0)?;
            }
        }
        let b = body(env)?;
        env.call(F_SETMODEL, &[ent(b), m])?;
        let b = body(env)?;
        let index = env.field(b, MODELINDEX)?;
        env.set_field(b, LOD0, index)?;
        for lod in [LOD1, LOD2] {
            if env.field_float(b, lod)? < 0.0 {
                env.set_field(b, lod, index)?;
            }
        }
        let s = variant(env, m, S_TORSO)?;
        if exists(env, s)? {
            let b = body(env)?;
            let torso = part(env, b, WEAPONENTITY)?;
            env.call(F_SETMODEL, &[ent(torso), s])?;
            let b = body(env)?;
            let torso = env.field(b, WEAPONENTITY)?;
            let tag = env.string(S_TAG_TORSO);
            env.call(F_SETATTACHMENT, &[ent(torso), ent(b), tag])?;
            let s = variant(env, m, S_HEAD)?;
            if exists(env, s)? {
                let b = body(env)?;
                let head = part(env, b, EXTERIOR)?;
                env.call(F_SETMODEL, &[ent(head), s])?;
                let b = body(env)?;
                let (head, torso) = (env.field(b, EXTERIOR)?, env.field(b, WEAPONENTITY)?);
                let tag = env.string(S_TAG_HEAD);
                env.call(F_SETATTACHMENT, &[ent(head), ent(torso), tag])?;
            } else {
                let b = body(env)?;
                drop_part(env, b, EXTERIOR)?;
            }
        } else {
            let b = body(env)?;
            drop_part(env, b, EXTERIOR)?;
            let b = body(env)?;
            drop_part(env, b, WEAPONENTITY)?;
        }
        let b = body(env)?;
        let old = env.field(b, PLAYERMODEL)?;
        env.call(F_UNZONE, &[[old, 0, 0]])?;
        let zoned = env.call(F_ZONE, &[m])?[0];
        let b = body(env)?;
        env.set_field(b, PLAYERMODEL, zoned)?;
        env.set_field_float(b, COLORMAP, 0.0)?;
        env.call(F_ANIM_SETUP, &[])?;
        Ok(Some([env.vm.globals[0]; 3]))
    }

    const LIST_GLOBALS: &[&str] = &[
        "self",
        "team_teams",
        "g_player_allowed_models",
        "g_player_allowed_models_red",
        "g_player_allowed_models_blue",
        "g_player_allowed_models_yellow",
        "g_player_allowed_models_pink",
    ];

    /// `player_body_model_list_allowed()`: the models a player may take,
    /// `g_player_allowed_models` or, in a team game, its team's list when
    /// set (red, blue, yellow, pink: `COLOR_TEAM1` to 4, 5 14 13 10),
    /// through `plugin_chain_player_body_model_list_allowed_mod`.
    pub(in super::super) const PLAYER_BODY_MODEL_LIST_ALLOWED: Rule = Rule {
        function: "player_body_model_list_allowed",
        cvar: "sv_rust_player_body",
        code: 0x141d30efa6642158,
        parms: &[],
        returns: 1,
        fields: &["team"],
        globals: LIST_GLOBALS,
        calls: &["plugin_chain_player_body_model_list_allowed_mod"],
        strings: &[],
        run: RuleRun::Acts(|env, _| {
            /// `COLOR_TEAM1` to `COLOR_TEAM4`.
            const TEAMS: [f32; 4] = [5.0, 14.0, 13.0, 10.0];
            let mut l = env.global(2);
            let me = env.global(0);
            let team = env.field_float(me, 0)?;
            if env.global_true(1) && team > 0.0 {
                if let Some(i) = TEAMS.iter().position(|&t| t == team) {
                    let list = env.global(3 + i);
                    if !env.vm.string(list as i32).is_empty() {
                        l = list;
                    }
                }
            }
            Ok(Some([env.call(0, &[[l, 0, 0]])?[0], 0, 0]))
        }),
    };

    const ALLOWED_CALLS: &[&str] = &["player_body_model_list_allowed", "vm_strcat", "str_car", "vm_strstrofs", "vm_substring", "vm_strlen", "str_shuffle_words"];
    const A_LIST: usize = 0;
    const A_STRCAT: usize = 1;
    const A_CAR: usize = 2;
    const A_STRSTROFS: usize = 3;
    const A_SUBSTRING: usize = 4;
    const A_STRLEN: usize = 5;
    const A_SHUFFLE: usize = 6;
    const ALLOWED_STRINGS: &[&str] = &[" ", ":", "models/player/", ".", " models/player/", "rexus"];
    const A_SPACE: usize = 0;
    const A_COLON: usize = 1;
    const A_PREFIX: usize = 2;
    const A_DOT: usize = 3;
    const A_SPACE_PREFIX: usize = 4;
    const A_REXUS: usize = 5;

    fn ofs(env: &mut RuleEnv, s: [u32; 3], what: [u32; 3], from: f32) -> anyhow::Result<f32> {
        Ok(f32::from_bits(env.call(A_STRSTROFS, &[s, what, arg(from)])?[0]))
    }

    fn sub(env: &mut RuleEnv, s: [u32; 3], from: f32, len: f32) -> anyhow::Result<[u32; 3]> {
        env.call(A_SUBSTRING, &[s, arg(from), arg(len)])
    }

    fn text<'a>(env: &'a RuleEnv, s: [u32; 3]) -> &'a [u8] {
        env.vm.string(s[0] as i32)
    }

    /// Whether `s` holds `" " + m + " "` or `" " + m + ":"`, tested in
    /// that order (the QuakeC's `||` stops at the first).
    fn listed(env: &mut RuleEnv, s: [u32; 3], m: [u32; 3]) -> anyhow::Result<bool> {
        let (space, colon) = (env.string(A_SPACE), env.string(A_COLON));
        let w = env.call(A_STRCAT, &[space, m, space])?;
        if ofs(env, s, w, 0.0)? >= 0.0 {
            return Ok(true);
        }
        let w = env.call(A_STRCAT, &[space, m, colon])?;
        Ok(ofs(env, s, w, 0.0)? >= 0.0)
    }

    /// `player_body_model_allowed(_playermodel)`: the model a player
    /// gets. Any when nothing is allowed; a listed one as is (with or
    /// without `models/player/`, alone or with a `:skin`); else the
    /// listed model of the same name with another extension (`nexus`
    /// read as `rexus`), cut at its space or colon; else, as for no
    /// model, the first of the list shuffled (without its skin).
    pub(in super::super) const PLAYER_BODY_MODEL_ALLOWED: Rule = Rule {
        function: "player_body_model_allowed",
        cvar: "sv_rust_player_body",
        code: 0x25cd21024f7d6471,
        parms: &[1],
        returns: 1,
        fields: &[],
        globals: &[],
        calls: ALLOWED_CALLS,
        strings: ALLOWED_STRINGS,
        run: RuleRun::Acts(model_allowed),
    };

    fn model_allowed(env: &mut RuleEnv, a: &[[u32; 3]]) -> anyhow::Result<Option<[u32; 3]>> {
        let pm = a[0];
        let mut allowed = env.call(A_LIST, &[])?;
        let space = env.string(A_SPACE);
        let s = env.call(A_STRCAT, &[space, allowed, space])?;
        let first = env.call(A_CAR, &[allowed])?;
        if text(env, first).is_empty() {
            return Ok(Some(pm));
        }
        'found: {
            if text(env, pm).is_empty() {
                break 'found;
            }
            if listed(env, s, pm)? {
                return Ok(Some(pm));
            }
            let head = sub(env, pm, 0.0, 14.0)?;
            let other = if text(env, head) == b"models/player/" {
                sub(env, pm, 14.0, -1.0)?
            } else {
                let prefix = env.string(A_PREFIX);
                env.call(A_STRCAT, &[prefix, pm])?
            };
            if listed(env, s, other)? {
                return Ok(Some(pm));
            }
            let len = f32::from_bits(env.call(A_STRLEN, &[pm])?[0]);
            let mut stem = sub(env, pm, 0.0, len - 4.0)?;
            let head = sub(env, stem, 0.0, 14.0)?;
            if text(env, head) == b"models/player/" {
                stem = sub(env, stem, 14.0, -1.0)?;
            }
            if text(env, stem) == b"nexus" {
                // The QuakeC's workaround for the disabled `nexus.zym`.
                stem = env.string(A_REXUS);
            }
            let (space, dot) = (env.string(A_SPACE), env.string(A_DOT));
            let w = env.call(A_STRCAT, &[space, stem, dot])?;
            let mut at = ofs(env, s, w, 0.0)?;
            if at < 0.0 {
                let long = env.string(A_SPACE_PREFIX);
                let w = env.call(A_STRCAT, &[long, stem, dot])?;
                at = ofs(env, s, w, 0.0)?;
            }
            if at < 0.0 {
                break 'found;
            }
            let (space, colon) = (env.string(A_SPACE), env.string(A_COLON));
            let next_space = ofs(env, s, space, at + 1.0)?;
            let next_colon = ofs(env, s, colon, at + 1.0)?;
            let end = if next_colon < 0.0 { next_space } else { rexuiz_game::quakec::min(&[next_space, next_colon]) };
            return Ok(Some(sub(env, s, at + 1.0, end - at - 1.0)?));
        }
        allowed = env.call(A_SHUFFLE, &[allowed])?;
        let mut first = env.call(A_CAR, &[allowed])?;
        let colon = env.string(A_COLON);
        if ofs(env, first, colon, 0.0)? > 0.0 {
            let at = ofs(env, first, colon, 0.0)?;
            first = sub(env, first, 0.0, at)?;
        }
        Ok(Some(first))
    }

    const SKIN_CALLS: &[&str] = &["player_body_model_list_allowed", "vm_substring", "vm_strcat", "str_car", "vm_strstrofs", "vm_ftos", "vm_strlen", "vm_stof"];
    const K_LIST: usize = 0;
    const K_SUBSTRING: usize = 1;
    const K_STRCAT: usize = 2;
    const K_CAR: usize = 3;
    const K_STRSTROFS: usize = 4;
    const K_FTOS: usize = 5;
    const K_STRLEN: usize = 6;
    const K_STOF: usize = 7;

    /// `player_body_allowed_skin(_playermodel, _skin)`: the skin a player
    /// gets with that model. Its own when nothing is allowed, or when the
    /// model is listed alone or with that skin (with or without
    /// `models/player/`, which is assumed); else the skin listed after
    /// the model's first `model:`; else its own.
    pub(in super::super) const PLAYER_BODY_ALLOWED_SKIN: Rule = Rule {
        function: "player_body_allowed_skin",
        cvar: "sv_rust_player_body",
        code: 0x55d318f0acf2b704,
        parms: &[1, 1],
        returns: 1,
        fields: &[],
        globals: &[],
        calls: SKIN_CALLS,
        strings: ALLOWED_STRINGS,
        run: RuleRun::Acts(allowed_skin),
    };

    fn allowed_skin(env: &mut RuleEnv, a: &[[u32; 3]]) -> anyhow::Result<Option<[u32; 3]>> {
        let (pm, skin) = (a[0], a[1]);
        let allowed = env.call(K_LIST, &[])?;
        let short = env.call(K_SUBSTRING, &[pm, arg(14.0), arg(-1.0)])?;
        let (space, colon) = (env.string(A_SPACE), env.string(A_COLON));
        let s = env.call(K_STRCAT, &[space, allowed, space])?;
        let first = env.call(K_CAR, &[allowed])?;
        if text(env, first).is_empty() {
            return Ok(Some(skin));
        }
        let found = |env: &mut RuleEnv, w: [u32; 3]| -> anyhow::Result<bool> { Ok(f32::from_bits(env.call(K_STRSTROFS, &[s, w, arg(0.0)])?[0]) >= 0.0) };
        // `" m "`, `" m:skin "`, `" short "`, `" short:skin "`, in that
        // order, `ftos` called just before its `strcat`.
        for m in [pm, short] {
            let w = env.call(K_STRCAT, &[space, m, space])?;
            if found(env, w)? {
                return Ok(Some(skin));
            }
            let n = env.call(K_FTOS, &[skin])?;
            let w = env.call(K_STRCAT, &[space, m, colon, n, space])?;
            if found(env, w)? {
                return Ok(Some(skin));
            }
        }
        let w = env.call(K_STRCAT, &[space, pm, colon])?;
        let at = f32::from_bits(env.call(K_STRSTROFS, &[s, w, arg(0.0)])?[0]);
        if at >= 0.0 {
            let len = f32::from_bits(env.call(K_STRLEN, &[pm])?[0]);
            let rest = env.call(K_SUBSTRING, &[allowed, arg(at + len + 1.0), arg(-1.0)])?;
            let word = env.call(K_CAR, &[rest])?;
            return Ok(Some([env.call(K_STOF, &[word])?[0], 0, 0]));
        }
        Ok(Some(skin))
    }

    /// `player_body_model_check(_playermodel)`: the model file a player
    /// gets: the allowed one for it, under `models/player/` when it has
    /// no folder, if its path is acceptable, at least 4 characters long
    /// and the file exists; else the allowed one for
    /// `models/player/rexus.dpm`. A fresh copy (`strcat`).
    pub(in super::super) const PLAYER_BODY_MODEL_CHECK: Rule = Rule {
        function: "player_body_model_check",
        cvar: "sv_rust_player_body",
        code: 0xdb0ae801f609e48d,
        parms: &[1],
        returns: 1,
        fields: &[],
        globals: &[],
        calls: &["player_body_model_allowed", "player_model_path_check", "vm_strlen", "vm_strstrofs", "vm_strcat", "file_exists"],
        strings: &["models/player/rexus.dpm", "/", "models/player/"],
        run: RuleRun::Acts(|env, a| {
            let rexus = env.string(0);
            let fallback = env.call(0, &[rexus])?;
            if !Vm::truth(env.call(1, &[a[0]])?[0]) {
                return Ok(Some(fallback));
            }
            let mut pm = env.call(0, &[a[0]])?;
            if f32::from_bits(env.call(2, &[pm])?[0]) < 4.0 {
                return Ok(Some(fallback));
            }
            let slash = env.string(1);
            if f32::from_bits(env.call(3, &[pm, slash, arg(0.0)])?[0]) < 0.0 {
                let prefix = env.string(2);
                pm = env.call(4, &[prefix, pm])?;
            }
            if !Vm::truth(env.call(5, &[pm])?[0]) {
                return Ok(Some(fallback));
            }
            Ok(Some(env.call(4, &[pm])?))
        }),
    };

    const SPECIES_FIELDS: &[&str] = &["flags", "classname", "body", "playermodel", "skinindex", "species", "model"];
    const P_FLAGS: usize = 0;
    const P_CLASSNAME: usize = 1;
    const P_BODY: usize = 2;
    const P_PLAYERMODEL: usize = 3;
    const P_SKININDEX: usize = 4;
    const P_SPECIES: usize = 5;
    const P_MODEL: usize = 6;

    const SPECIES_CALLS: &[&str] = &[
        "nextent",
        "vm_num_for_edict",
        "player_sound_copy",
        "search_begin",
        "search_getsize",
        "search_getfilename",
        "fclose",
        "fopen",
        "fgets",
        "vm_stof",
        "tokenize_console",
        "argv",
        "search_end",
        "player_sound_update",
        "vm_ftos",
        "print",
    ];
    const Q_NEXTENT: usize = 0;
    const Q_NUM: usize = 1;
    const Q_SOUND_COPY: usize = 2;
    const Q_SEARCH: usize = 3;
    const Q_SIZE: usize = 4;
    const Q_FILENAME: usize = 5;
    const Q_FCLOSE: usize = 6;
    const Q_FOPEN: usize = 7;
    const Q_FGETS: usize = 8;
    const Q_STOF: usize = 9;
    const Q_TOKENIZE: usize = 10;
    const Q_ARGV: usize = 11;
    const Q_SEARCH_END: usize = 12;
    const Q_SOUND_UPDATE: usize = 13;
    const Q_FTOS: usize = 14;
    const Q_PRINT: usize = 15;

    const SPECIES_STRINGS: &[&str] = &["models/player/*.txt", "No skin file for ", ":", "\n"];

    /// The species a model's text file names (`species <name>`), the
    /// `SPECIES_*` values (`client-server/species.qh`).
    fn species(name: &[u8]) -> Option<f32> {
        Some(match name {
            b"human" => 0.0,
            b"alien" => 2.0,
            b"robot_shiny" => 5.0,
            b"robot_rusty" => 4.0,
            b"robot_solid" => 1.0,
            b"animal" => 3.0,
            b"reserved" => 15.0,
            _ => return None,
        })
    }

    /// `player_species_setup()`: a player's species (and voice). Another
    /// player's with the same model and skin is copied (its sounds too);
    /// else read from `models/player/*.txt`, whose third line is a skin,
    /// fourth a model and fifth `species <name>`: first the files of its
    /// model and skin, then of its model and skin 0; human when none
    /// names one (with a console line), its sounds loaded again.
    pub(in super::super) const PLAYER_SPECIES_SETUP: Rule = Rule {
        function: "player_species_setup",
        cvar: "sv_rust_player_body",
        code: 0xf999d1c5bf6231a2,
        parms: &[],
        returns: 0,
        fields: SPECIES_FIELDS,
        globals: &["self", "client_max_count"],
        calls: SPECIES_CALLS,
        strings: SPECIES_STRINGS,
        run: RuleRun::Acts(species_setup),
    };

    fn species_setup(env: &mut RuleEnv, _: &[[u32; 3]]) -> anyhow::Result<Option<[u32; 3]>> {
        const G_SELF: usize = 0;
        const G_MAX: usize = 1;
        let me = env.global(G_SELF);
        let my_body = env.field(me, P_BODY)?;
        let mine = env.vm.string(env.field(my_body, P_PLAYERMODEL)? as i32).to_vec();
        let mut pl = 0;
        loop {
            pl = env.call(Q_NEXTENT, &[ent(pl)])?[0];
            if !Vm::truth(pl) || !(f32::from_bits(env.call(Q_NUM, &[ent(pl)])?[0]) <= env.global_float(G_MAX)) {
                break;
            }
            if env.field_float(pl, P_FLAGS)? as i32 & FL_CLIENT == 0 || !env.field_is(pl, P_CLASSNAME, b"player")? || pl == me {
                continue;
            }
            let body = env.field(pl, P_BODY)?;
            if !Vm::truth(body) || env.vm.string(env.field(body, P_PLAYERMODEL)? as i32) != mine.as_slice() {
                continue;
            }
            if env.field_float(pl, P_SKININDEX)? != env.field_float(me, P_SKININDEX)? {
                continue;
            }
            let s = env.field(pl, P_SPECIES)?;
            env.set_field(me, P_SPECIES, s)?;
            env.call(Q_SOUND_COPY, &[ent(me), ent(pl)])?;
            return Ok(Some([env.vm.globals[0]; 3]));
        }
        env.set_field_float(me, P_SPECIES, 0.0)?;
        let pattern = env.string(0);
        let glob = f32::from_bits(env.call(Q_SEARCH, &[pattern, arg(1.0), arg(1.0)])?[0]);
        if glob < 0.0 {
            return Ok(Some([env.vm.globals[0]; 3]));
        }
        let mut fh = -1.0f32;
        let mut found = None;
        'search: for j in 0..=1 {
            let mut i = 0.0f32;
            while i < f32::from_bits(env.call(Q_SIZE, &[arg(glob)])?[0]) {
                let name = env.call(Q_FILENAME, &[arg(glob), arg(i)])?;
                i += 1.0;
                if fh > 0.0 {
                    env.call(Q_FCLOSE, &[arg(fh)])?;
                }
                // `FILE_READ`.
                fh = f32::from_bits(env.call(Q_FOPEN, &[name, arg(0.0)])?[0]);
                if fh < 0.0 {
                    continue;
                }
                env.call(Q_FGETS, &[arg(fh)])?;
                env.call(Q_FGETS, &[arg(fh)])?;
                let line = env.call(Q_FGETS, &[arg(fh)])?;
                let sk = f32::from_bits(env.call(Q_STOF, &[line])?[0]);
                let me = env.global(G_SELF);
                // The second pass skips the skin test.
                let want = if j == 1 { 0.0 } else { env.field_float(me, P_SKININDEX)? };
                if sk != want {
                    continue;
                }
                let line = env.call(Q_FGETS, &[arg(fh)])?;
                let me = env.global(G_SELF);
                let body = env.field(me, P_BODY)?;
                if env.vm.string(line[0] as i32) != env.vm.string(env.field(body, P_MODEL)? as i32) {
                    continue;
                }
                let l = env.call(Q_FGETS, &[arg(fh)])?;
                if f32::from_bits(env.call(Q_TOKENIZE, &[l])?[0]) != 2.0 {
                    continue;
                }
                let w = env.call(Q_ARGV, &[arg(0.0)])?;
                if env.vm.string(w[0] as i32) != b"species" {
                    continue;
                }
                let w = env.call(Q_ARGV, &[arg(1.0)])?;
                if let Some(s) = species(env.vm.string(w[0] as i32)) {
                    found = Some(s);
                    break 'search;
                }
            }
        }
        let me = env.global(G_SELF);
        match found {
            Some(s) => env.set_field_float(me, P_SPECIES, s)?,
            None => {
                let body = env.field(me, P_BODY)?;
                let model = env.field(body, P_MODEL)?;
                let n = env.call(Q_FTOS, &[[env.field(me, P_SKININDEX)?, 0, 0]])?;
                let (a, b, c) = (env.string(1), env.string(2), env.string(3));
                env.call(Q_PRINT, &[a, [model, 0, 0], b, n, c])?;
            }
        }
        if fh > 0.0 {
            env.call(Q_FCLOSE, &[arg(fh)])?;
        }
        env.call(Q_SEARCH_END, &[arg(glob)])?;
        env.call(Q_SOUND_UPDATE, &[])?;
        Ok(Some([env.vm.globals[0]; 3]))
    }
}

/// A player's animations (`server/player/body.qc`): the defaults, then
/// the model's `.animinfo`, `.animinfo2` and Quake 3 files. Switched by
/// `sv_rust_player_body`.
pub(super) mod anim {
    use super::super::{arg, ent};
    use crate::vm::{Rule, RuleEnv, RuleRun, Vm};

    /// The animations `player_body_animation_setup` gives by default
    /// (legacy `.zym` models without `.animinfo`), as frame, frames and
    /// rate, in its order: `die1` to `backleft` (with `dead1` and
    /// `dead2` before `forwardright`), then `melee` and `melee2` unset.
    const DEFAULTS: [(&str, [f32; 3]); 25] = [
        ("anim_die1", [0.0, 1.0, 0.5]),
        ("anim_die2", [1.0, 1.0, 0.5]),
        ("anim_draw", [2.0, 1.0, 3.0]),
        ("anim_duck", [3.0, 1.0, 100.0]),
        ("anim_duckwalk", [4.0, 1.0, 1.0]),
        ("anim_duckjump", [5.0, 1.0, 100.0]),
        ("anim_duckidle", [6.0, 1.0, 1.0]),
        ("anim_idle", [7.0, 1.0, 1.0]),
        ("anim_jump", [8.0, 1.0, 100.0]),
        ("anim_pain1", [9.0, 1.0, 2.0]),
        ("anim_pain2", [10.0, 1.0, 2.0]),
        ("anim_shoot", [11.0, 1.0, 5.0]),
        ("anim_taunt", [12.0, 1.0, 0.33]),
        ("anim_run", [13.0, 1.0, 1.0]),
        ("anim_runbackwards", [14.0, 1.0, 1.0]),
        ("anim_strafeleft", [15.0, 1.0, 1.0]),
        ("anim_straferight", [16.0, 1.0, 1.0]),
        ("anim_dead1", [17.0, 1.0, 1.0]),
        ("anim_dead2", [18.0, 1.0, 1.0]),
        ("anim_forwardright", [19.0, 1.0, 1.0]),
        ("anim_forwardleft", [20.0, 1.0, 1.0]),
        ("anim_backright", [21.0, 1.0, 1.0]),
        ("anim_backleft", [22.0, 1.0, 1.0]),
        ("anim_melee", [0.0, 0.0, 0.0]),
        ("anim_melee2", [0.0, 0.0, 0.0]),
    ];

    /// `player_body_animation_setup()`: `self`'s animations set to the
    /// defaults (no akimbo shift nor left hand), then loaded from its
    /// body's model files (`player_body_animation_load`); a melee without
    /// one is the shot, a second melee without one frame 0 for 1 frame at
    /// 2 per second. The body then idles from the start, its weapon
    /// standing (`anim_set`, restarted, not looped nor overriding).
    pub(in super::super) const PLAYER_BODY_ANIMATION_SETUP: Rule = Rule {
        function: "player_body_animation_setup",
        cvar: "sv_rust_player_body",
        code: 0xbc46518a72ffb8b1,
        parms: &[],
        returns: 0,
        fields: &[
            "anim_die1", "anim_die2", "anim_draw", "anim_duck", "anim_duckwalk", "anim_duckjump", "anim_duckidle", "anim_idle", "anim_jump", "anim_pain1", "anim_pain2", "anim_shoot", "anim_taunt",
            "anim_run", "anim_runbackwards", "anim_strafeleft", "anim_straferight", "anim_dead1", "anim_dead2", "anim_forwardright", "anim_forwardleft", "anim_backright", "anim_backleft", "anim_melee",
            "anim_melee2", "akimbo_animation_shift", "akimbo_use_left_hand", "body", "model", "weaponentity", "anim_stand",
        ],
        globals: &["self"],
        calls: &["player_body_animation_load", "anim_set"],
        strings: &[],
        run: RuleRun::Acts(|env, _| {
            const IDLE: usize = 7;
            const SHOOT: usize = 11;
            const MELEE: usize = 23;
            const MELEE2: usize = 24;
            const SHIFT: usize = 25;
            const LEFT_HAND: usize = 26;
            const BODY: usize = 27;
            const MODEL: usize = 28;
            const WEAPONENTITY: usize = 29;
            const STAND: usize = 30;
            let me = env.global(0);
            for (k, (_, v)) in DEFAULTS.iter().enumerate() {
                env.set_field_vec(me, k, *v)?;
            }
            env.set_field_float(me, SHIFT, 0.0)?;
            env.set_field_vec(me, LEFT_HAND, [0.0; 3])?;
            let model = env.field(env.field(me, BODY)?, MODEL)?;
            env.call(0, &[ent(me), [model, 0, 0]])?;
            let me = env.global(0);
            if env.field_vec(me, MELEE)? == [0.0; 3] {
                let shoot = env.field_vec(me, SHOOT)?;
                env.set_field_vec(me, MELEE, shoot)?;
            }
            if env.field_vec(me, MELEE2)? == [0.0; 3] {
                env.set_field_vec(me, MELEE2, [0.0, 1.0, 2.0])?;
            }
            let body = env.field(me, BODY)?;
            let idle = env.field_vector(me, IDLE)?;
            env.call(1, &[ent(body), idle, arg(1.0), arg(0.0), arg(0.0)])?;
            let me = env.global(0);
            let weapon = env.field(env.field(me, BODY)?, WEAPONENTITY)?;
            if Vm::truth(weapon) {
                let weapon = env.field(env.field(me, BODY)?, WEAPONENTITY)?;
                let stand = env.field_vector(me, STAND)?;
                env.call(1, &[ent(weapon), stand, arg(1.0), arg(0.0), arg(0.0)])?;
            }
            Ok(Some([env.vm.globals[0]; 3]))
        }),
    };

    /// `player_body_animation_load(e, _model)`: `e`'s animations from
    /// `_model.animinfo` (a line each, `anim_parseline`, from `die1` to
    /// `backleft`, `self`'s `dead1` and `dead2` the last frames of its
    /// deaths), its body at scale 1 without colour mod at its origin,
    /// then the `name x y z` lines of `_model.animinfo2` (up to an empty
    /// line, `/` comments skipped; `player_body_animation_parse_line`),
    /// each file's parse errors told; and a body holding a weapon reads
    /// its Quake 3 animations (`player_body_animation_q3_load`).
    pub(in super::super) const PLAYER_BODY_ANIMATION_LOAD: Rule = Rule {
        function: "player_body_animation_load",
        cvar: "sv_rust_player_body",
        code: 0x460a3fbfb8cbce2b,
        parms: &[1, 1],
        returns: 0,
        fields: &[
            "anim_die1", "anim_die2", "anim_draw", "anim_duck", "anim_duckwalk", "anim_duckjump", "anim_duckidle", "anim_idle", "anim_jump", "anim_pain1", "anim_pain2", "anim_shoot", "anim_taunt",
            "anim_run", "anim_runbackwards", "anim_strafeleft", "anim_straferight", "anim_forwardright", "anim_forwardleft", "anim_backright", "anim_backleft", "anim_dead1", "anim_dead2", "body", "scale",
            "usecolormod", "weaponentity",
        ],
        globals: &["self", "anim_parseerror", "player_body_animation_parse_line_error"],
        calls: &["vm_strcat", "fopen", "anim_parseline", "fclose", "print", "setorigin", "fgets", "vm_substring", "player_body_animation_parse_line", "player_body_animation_q3_load"],
        strings: &[".animinfo", "Parse error in ", ", some player animations are broken\n", ".animinfo2", "/"],
        run: RuleRun::Acts(|env, a| {
            const PARSED: usize = 21;
            const DIE1: usize = 0;
            const DIE2: usize = 1;
            const DEAD1: usize = 21;
            const DEAD2: usize = 22;
            const BODY: usize = 23;
            const SCALE: usize = 24;
            const USECOLORMOD: usize = 25;
            const WEAPONENTITY: usize = 26;
            const G_SELF: usize = 0;
            const G_PARSEERROR: usize = 1;
            const G_LINE_ERROR: usize = 2;
            const F_STRCAT: usize = 0;
            const F_FOPEN: usize = 1;
            const F_PARSELINE: usize = 2;
            const F_FCLOSE: usize = 3;
            const F_PRINT: usize = 4;
            const F_SETORIGIN: usize = 5;
            const F_FGETS: usize = 6;
            const F_SUBSTRING: usize = 7;
            const F_PARSE_LINE: usize = 8;
            const F_Q3_LOAD: usize = 9;
            let (e, model) = (a[0][0], a[1]);
            let broken = |env: &mut RuleEnv, name: [u32; 3]| -> anyhow::Result<()> {
                let (head, tail) = (env.string(1), env.string(2));
                env.call(F_PRINT, &[head, name, tail])?;
                Ok(())
            };
            let suffix = env.string(0);
            let name = env.call(F_STRCAT, &[model, suffix])?;
            // `FILE_READ`.
            let file = env.call(F_FOPEN, &[name, arg(0.0)])?;
            env.set_global_float(G_PARSEERROR, 0.0);
            if f32::from_bits(file[0]) >= 0.0 {
                for k in 0..PARSED {
                    let field = env.field_ofs(k);
                    env.call(F_PARSELINE, &[ent(e), file, [field, 0, 0]])?;
                }
                env.call(F_FCLOSE, &[file])?;
                // `'0 1 1' + '1 0 0' * (die_x + die_y - 1)`, on `self`.
                for (die, dead) in [(DIE1, DEAD1), (DIE2, DEAD2)] {
                    let me = env.global(G_SELF);
                    let d = env.field_vec(me, die)?;
                    let x = d[0] + d[1] - 1.0;
                    env.set_field_vec(me, dead, [0.0 + 1.0 * x, 1.0 + 0.0 * x, 1.0 + 0.0 * x])?;
                }
                if env.global_true(G_PARSEERROR) {
                    broken(env, name)?;
                }
            }
            let body = env.field(e, BODY)?;
            env.set_field_float(body, SCALE, 1.0)?;
            let body = env.field(e, BODY)?;
            env.set_field_float(body, USECOLORMOD, 0.0)?;
            let body = env.field(e, BODY)?;
            env.call(F_SETORIGIN, &[ent(body), [0; 3]])?;
            let suffix = env.string(3);
            let name = env.call(F_STRCAT, &[model, suffix])?;
            env.set_global_float(G_LINE_ERROR, 0.0);
            let file = env.call(F_FOPEN, &[name, arg(0.0)])?;
            if f32::from_bits(file[0]) >= 0.0 {
                loop {
                    let line = env.call(F_FGETS, &[file])?;
                    if env.vm.string(line[0] as i32).is_empty() {
                        break;
                    }
                    let first = env.call(F_SUBSTRING, &[line, arg(0.0), arg(1.0)])?;
                    if env.vm.string(first[0] as i32) == b"/" {
                        continue;
                    }
                    env.call(F_PARSE_LINE, &[ent(e), line])?;
                }
                env.call(F_FCLOSE, &[file])?;
                if env.global_true(G_LINE_ERROR) {
                    broken(env, name)?;
                }
            }
            let me = env.global(G_SELF);
            if Vm::truth(env.field(env.field(me, BODY)?, WEAPONENTITY)?) {
                let me = env.global(G_SELF);
                env.call(F_Q3_LOAD, &[ent(me), model])?;
            }
            Ok(Some([env.vm.globals[0]; 3]))
        }),
    };
}
