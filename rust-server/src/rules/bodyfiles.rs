//! The players' model files (`server/player/body.qc`): the models
//! found, allowed and precached with their levels of detail, parts and
//! sounds, the model menu (`cmd modelselect`), and each model's
//! animations read from its `.animinfo` lines or its Quake 3
//! `.q3animations` file. Switched by `sv_rust_body_files`; the bodies at
//! play are in [`super::body`].
//!
//! Compatibility kept from the QuakeC as compiled:
//! - every text and file name is built by the same calls in the same
//!   order, so the temporary strings are the same;
//! - `e.body.scale = stof(argv(1))` reads `e.body` before the call;
//! - a Quake 3 walk's leg shift is `a_x - anim_taunt_x`, taken from the
//!   frames after it, and a raise adds its first frame to the draw's
//!   length;
//! - `!dlc_requested(d)` compares the float with 0, `if (x)` tests the
//!   bits of a float or the reference of a string.

use super::{arg, ent, vec3};
use crate::vm::{Rule, RuleEnv, RuleRun, Vm};

/// A void function's result: the return slot left as it is.
fn void(env: &RuleEnv) -> anyhow::Result<Option<[u32; 3]>> {
    Ok(Some([env.vm.globals[0]; 3]))
}

/// A float result of a call.
fn f(v: [u32; 3]) -> f32 {
    f32::from_bits(v[0])
}

/// Whether the strings `a` and `b` have the same text (`==` on strings).
fn same(env: &RuleEnv, a: u32, b: u32) -> bool {
    env.vm.string(a as i32) == env.vm.string(b as i32)
}

/// A string as an argument.
fn s(v: u32) -> [u32; 3] {
    [v, 0, 0]
}

/// `MSG_ONE`, `SVC_TEMPENTITY` and `NET_TE_CSQC_MODELSELECT`.
const MSG_ONE: f32 = 1.0;
const SVC_TEMPENTITY: f32 = 23.0;
const NET_TE_CSQC_MODELSELECT: f32 = 119.0;
/// `FILE_READ`.
const FILE_READ: f32 = 0.0;
/// The shortest player model path kept (`models/player/` and a name of
/// at least one letter with its extension).
const MODEL_PATH_MIN: f32 = 19.0;
/// The length of `models/player/`.
const MODEL_DIR_LEN: f32 = 14.0;

/// `float(string s, float i) player_body_cmd_client_handle`: the client
/// command `modelselect` answered (the client's model and skin, the
/// models allowed, in a temporary entity message to `self`), the others
/// passed on.
pub(super) const PLAYER_BODY_CMD_CLIENT_HANDLE: Rule = Rule {
    function: "player_body_cmd_client_handle",
    cvar: "sv_rust_body_files",
    code: 0x4cdd7ed2779521,
    parms: &[1, 1],
    returns: 1,
    fields: &["body", "playermodel", "playerskin"],
    globals: &["self", "msg_entity", "player_body_cmd_client_handle_next"],
    calls: &["vm_WriteByte", "vm_WriteString", "vm_stof", "player_body_model_list_allowed"],
    strings: &["modelselect"],
    run: RuleRun::Acts(|env, a| {
        if !same(env, a[0][0], env.string(0)[0]) {
            let next = env.global(2);
            if next == 0 {
                return Ok(None);
            }
            let r = env.call_function(next as usize, &[a[0], a[1]])?;
            return Ok(Some(r));
        }
        let me = env.global(0);
        env.set_global(1, me);
        env.call(0, &[arg(MSG_ONE), arg(SVC_TEMPENTITY)])?;
        env.call(0, &[arg(MSG_ONE), arg(NET_TE_CSQC_MODELSELECT)])?;
        let me = env.global(0);
        let body = env.field(me, 0)?;
        let model = s(env.field(body, 1)?);
        env.call(1, &[arg(MSG_ONE), model])?;
        let me = env.global(0);
        let body = env.field(me, 0)?;
        let skin = env.call(2, &[s(env.field(body, 2)?)])?;
        env.call(0, &[arg(MSG_ONE), skin])?;
        let list = env.call(3, &[])?;
        env.call(1, &[arg(MSG_ONE), list])?;
        Ok(super::float(1.0))
    }),
};

/// `void(void(string item, string cmd) add)
/// player_body_gamemenu_add_items`: the game menu's "Change model" item
/// when any model or more than one is allowed, then the next items.
pub(super) const PLAYER_BODY_GAMEMENU_ADD_ITEMS: Rule = Rule {
    function: "player_body_gamemenu_add_items",
    cvar: "sv_rust_body_files",
    code: 0x1cc0c501048576e5,
    parms: &[1],
    returns: 0,
    fields: &[],
    globals: &["g_player_allowed_models", "player_body_gamemenu_add_items_next"],
    calls: &["str_cdr"],
    strings: &["", "Change model", "cmd modelselect;"],
    run: RuleRun::Acts(|env, a| {
        let add = a[0][0];
        let next = env.global(1);
        if add == 0 || next == 0 {
            return Ok(None);
        }
        let empty = env.string(0)[0];
        let allowed = env.global(0);
        let shown = same(env, allowed, empty) || {
            let rest = env.call(0, &[s(allowed)])?;
            !same(env, rest[0], empty)
        };
        if shown {
            env.call_function(add as usize, &[env.string(1), env.string(2)])?;
        }
        env.call_function(env.global(1) as usize, &[s(add)])?;
        void(env)
    }),
};

/// `float(string s) player_body_all_models_allowed`: whether the list
/// `s` allows every model: empty, or holding a lone `*`.
pub(super) const PLAYER_BODY_ALL_MODELS_ALLOWED: Rule = Rule {
    function: "player_body_all_models_allowed",
    cvar: "sv_rust_body_files",
    code: 0x43c222a415effb58,
    parms: &[1],
    returns: 1,
    fields: &[],
    globals: &[],
    calls: &["str_car", "str_cdr", "vm_strstrofs"],
    strings: &["", "*"],
    run: RuleRun::Acts(|env, a| {
        let list = a[0];
        let mut head = env.call(0, &[list])?;
        let mut tail = env.call(1, &[list])?;
        let empty = env.string(0)[0];
        if same(env, head[0], empty) {
            return Ok(super::float(1.0));
        }
        if f(env.call(2, &[list, env.string(1), arg(0.0)])?) < 0.0 {
            return Ok(super::float(0.0));
        }
        while !same(env, head[0], empty) {
            if same(env, head[0], env.string(1)[0]) {
                return Ok(super::float(1.0));
            }
            head = env.call(0, &[tail])?;
            tail = env.call(1, &[tail])?;
        }
        Ok(super::float(0.0))
    }),
};

/// `string(string s) player_body_find_models`: the player models
/// matching the pattern `s`, a space before each: not disabled
/// (`g_player_disabled_models`, by path or by name under
/// `models/player/`), with a good path, their DLC (if any) requested;
/// those under `models/player/` by name.
pub(super) const PLAYER_BODY_FIND_MODELS: Rule = Rule {
    function: "player_body_find_models",
    cvar: "sv_rust_body_files",
    code: 0xcbc256a4c03b0aa5,
    parms: &[1],
    returns: 1,
    fields: &[],
    globals: &["g_player_disabled_models"],
    calls: &["search_begin", "search_getsize", "vm_strcat", "search_getfilename", "vm_strstrofs", "player_model_path_check", "dlc_by_file", "dlc_requested", "vm_substring", "search_end"],
    strings: &["", " ", "models/player/"],
    run: RuleRun::Acts(|env, a| {
        const C_STRCAT: usize = 2;
        const C_STRSTROFS: usize = 4;
        let glob = env.call(0, &[a[0], arg(1.0), arg(1.0)])?;
        if f(glob) < 0.0 {
            return Ok(Some(env.string(0)));
        }
        let n = f(env.call(1, &[glob])?);
        let mut list = env.string(0);
        let space = env.string(1);
        let disabled = env.call(C_STRCAT, &[space, s(env.global(0)), space])?;
        // Whether ` m ` is in the disabled list.
        let disabled_has = |env: &mut RuleEnv, m: [u32; 3]| -> anyhow::Result<bool> {
            let word = env.call(C_STRCAT, &[space, m, space])?;
            Ok(f(env.call(C_STRSTROFS, &[disabled, word, arg(0.0)])?) >= 0.0)
        };
        let mut i = 0.0f32;
        while i < n {
            let mut m = env.call(3, &[glob, arg(i)])?;
            i += 1.0;
            if disabled_has(env, m)? {
                continue;
            }
            if !Vm::truth(env.call(5, &[m])?[0]) {
                continue;
            }
            let d = env.call(6, &[m])?;
            if !same(env, d[0], env.string(0)[0]) && f(env.call(7, &[d])?) == 0.0 {
                continue;
            }
            if f(env.call(C_STRSTROFS, &[m, env.string(2), arg(0.0)])?) == 0.0 {
                m = env.call(8, &[m, arg(MODEL_DIR_LEN), arg(-1.0)])?;
                if disabled_has(env, m)? {
                    continue;
                }
            }
            list = env.call(C_STRCAT, &[list, space, m])?;
        }
        env.call(9, &[glob])?;
        Ok(Some(list))
    }),
};

/// `void(string pattern) player_body_precache_all_models`: each player
/// model matching `pattern` with a good path precached
/// (`player_body_precache`).
pub(super) const PLAYER_BODY_PRECACHE_ALL_MODELS: Rule = Rule {
    function: "player_body_precache_all_models",
    cvar: "sv_rust_body_files",
    code: 0x33cd7f6aef03b1f7,
    parms: &[1],
    returns: 0,
    fields: &[],
    globals: &[],
    calls: &["search_begin", "search_getsize", "search_getfilename", "player_model_path_check", "player_body_precache", "search_end"],
    strings: &[],
    run: RuleRun::Acts(|env, a| {
        let glob = env.call(0, &[a[0], arg(1.0), arg(0.0)])?;
        if f(glob) < 0.0 {
            return void(env);
        }
        let n = f(env.call(1, &[glob])?);
        let mut i = 0.0f32;
        while i < n {
            let file = env.call(2, &[glob, arg(i)])?;
            if Vm::truth(env.call(3, &[file])?[0]) {
                env.call(4, &[file])?;
            }
            i += 1.0;
        }
        env.call(5, &[glob])?;
        void(env)
    }),
};

/// `void(string list) player_body_precache`: each model of `list`
/// (`name` or `path`, with `:skin` for one skin's sounds; a name under
/// `models/player/`) precached with its DLC, its levels of detail, torso
/// and head when they exist, and its sounds (the skin's, else every
/// skin's found, then the model's).
pub(super) const PLAYER_BODY_PRECACHE: Rule = Rule {
    function: "player_body_precache",
    cvar: "sv_rust_body_files",
    code: 0xb106699f50b1ee29,
    parms: &[1],
    returns: 0,
    fields: &[],
    globals: &[],
    calls: &[
        "str_car",
        "vm_strstrofs",
        "vm_substring",
        "vm_strcat",
        "vm_strlen",
        "str_cdr",
        "print",
        "precache_model",
        "dlc_add_dlc_or_pk3_by_file",
        "file_exists",
        "player_sound_precache",
        "search_begin",
        "search_getsize",
        "search_getfilename",
        "search_end",
    ],
    strings: &["", ":", "/", "models/player/", "Precaching player model: ", "\n", "_lod1", "_lod2", "_torso", "_head", "_", ".sounds", "_*.sounds"],
    run: RuleRun::Acts(|env, a| {
        const C_STRSTROFS: usize = 1;
        const C_SUBSTRING: usize = 2;
        const C_STRCAT: usize = 3;
        const C_PRECACHE: usize = 7;
        const C_SOUNDS: usize = 10;
        let mut list = a[0];
        let empty = env.string(0)[0];
        let mut skin = env.string(0);
        loop {
            let mut m = env.call(0, &[list])?;
            if same(env, m[0], empty) {
                break;
            }
            let colon = f(env.call(C_STRSTROFS, &[m, env.string(1), arg(0.0)])?);
            if colon > 0.0 {
                skin = env.call(C_SUBSTRING, &[m, arg(colon + 1.0), arg(-1.0)])?;
                m = env.call(C_SUBSTRING, &[m, arg(0.0), arg(colon)])?;
            }
            if f(env.call(C_STRSTROFS, &[m, env.string(2), arg(0.0)])?) < 0.0 {
                m = env.call(C_STRCAT, &[env.string(3), m])?;
            }
            let l = f(env.call(4, &[m])?);
            if l >= MODEL_PATH_MIN {
                let prefix = env.call(C_SUBSTRING, &[m, arg(0.0), arg(l - 4.0)])?;
                let suffix = env.call(C_SUBSTRING, &[m, arg(l - 4.0), arg(4.0)])?;
                env.call(6, &[env.string(4), m, env.string(5)])?;
                env.call(C_PRECACHE, &[m])?;
                env.call(8, &[m])?;
                for part in 6..10 {
                    let file = env.call(C_STRCAT, &[prefix, env.string(part), suffix])?;
                    if Vm::truth(env.call(9, &[file])?[0]) {
                        env.call(C_PRECACHE, &[file])?;
                    }
                }
                if colon > 0.0 {
                    let file = env.call(C_STRCAT, &[m, env.string(10), skin, env.string(11)])?;
                    env.call(C_SOUNDS, &[file])?;
                } else {
                    let pattern = env.call(C_STRCAT, &[m, env.string(12)])?;
                    let glob = env.call(11, &[pattern, arg(1.0), arg(0.0)])?;
                    if f(glob) >= 0.0 {
                        let n = f(env.call(12, &[glob])?);
                        let mut i = 0.0f32;
                        while i < n {
                            let file = env.call(13, &[glob, arg(i)])?;
                            env.call(C_SOUNDS, &[file])?;
                            i += 1.0;
                        }
                        env.call(14, &[glob])?;
                    }
                }
                let file = env.call(C_STRCAT, &[m, env.string(11)])?;
                env.call(C_SOUNDS, &[file])?;
            }
            list = env.call(5, &[list])?;
        }
        void(env)
    }),
};

/// The animation fields `player_body_animation_parse_line` reads, by
/// their names in an `.animinfo` file, in the QuakeC's order (their
/// place in the rule's fields after the first six).
const ANIM_NAMES: [&str; 26] = [
    "die1", "die2", "draw", "duck", "duckwalk", "duckjump", "duckidle", "idle", "jump", "pain1", "pain2", "shoot", "taunt", "run",
    "runbackwards", "strafeleft", "straferight", "forwardright", "forwardleft", "backright", "backleft", "melee", "melee2", "dead1",
    "dead2", "stand",
];

/// `void(entity e, string s) player_body_animation_parse_line`: one
/// line of a model's `.animinfo`: its body's `scale` or `usecolormod`,
/// its `akimbo_shift`, `akimbo_use_left_hand` (3 numbers), its body's
/// `origin` or an animation (first frame, frames, speed). A short line
/// or an unknown name sets `player_body_animation_parse_line_error`
/// (printed).
pub(super) const PLAYER_BODY_ANIMATION_PARSE_LINE: Rule = Rule {
    function: "player_body_animation_parse_line",
    cvar: "sv_rust_body_files",
    code: 0xbb7578ccc0338337,
    parms: &[1, 1],
    returns: 0,
    fields: &[
        "body",
        "scale",
        "akimbo_animation_shift",
        "usecolormod",
        "akimbo_use_left_hand",
        "akimbo_use_left_hand_y",
        "akimbo_use_left_hand_z",
        "anim_die1",
        "anim_die2",
        "anim_draw",
        "anim_duck",
        "anim_duckwalk",
        "anim_duckjump",
        "anim_duckidle",
        "anim_idle",
        "anim_jump",
        "anim_pain1",
        "anim_pain2",
        "anim_shoot",
        "anim_taunt",
        "anim_run",
        "anim_runbackwards",
        "anim_strafeleft",
        "anim_straferight",
        "anim_forwardright",
        "anim_forwardleft",
        "anim_backright",
        "anim_backleft",
        "anim_melee",
        "anim_melee2",
        "anim_dead1",
        "anim_dead2",
        "anim_stand",
    ],
    globals: &["player_body_animation_parse_line_error"],
    calls: &["tokenize_console", "argv", "vm_stof", "print", "setorigin"],
    strings: &[
        "scale",
        "akimbo_shift",
        "usecolormod",
        "akimbo_use_left_hand",
        "line ",
        " have not enough arguments\n",
        "origin",
        "Unknown field name: ",
        "\n",
        "die1",
        "die2",
        "draw",
        "duck",
        "duckwalk",
        "duckjump",
        "duckidle",
        "idle",
        "jump",
        "pain1",
        "pain2",
        "shoot",
        "taunt",
        "run",
        "runbackwards",
        "strafeleft",
        "straferight",
        "forwardright",
        "forwardleft",
        "backright",
        "backleft",
        "melee",
        "melee2",
        "dead1",
        "dead2",
        "stand",
    ],
    run: RuleRun::Acts(|env, a| {
        const F_BODY: usize = 0;
        const F_ANIM: usize = 7;
        const S_ANIM: usize = 9;
        const C_ARGV: usize = 1;
        const C_STOF: usize = 2;
        let e = a[0][0];
        let line = a[1];
        // `stof(argv(k))`.
        let number = |env: &mut RuleEnv, k: f32| -> anyhow::Result<f32> {
            let word = env.call(C_ARGV, &[arg(k)])?;
            Ok(f(env.call(C_STOF, &[word])?))
        };
        let c = f(env.call(0, &[line])?);
        if c < 2.0 {
            env.set_global_float(0, 1.0);
            return void(env);
        }
        let name = env.call(C_ARGV, &[arg(0.0)])?[0];
        if same(env, name, env.string(0)[0]) && c >= 2.0 {
            let body = env.field(e, F_BODY)?;
            let v = number(env, 1.0)?;
            env.set_field_float(body, 1, v)?;
            return void(env);
        }
        if same(env, name, env.string(1)[0]) && c >= 2.0 {
            let v = number(env, 1.0)?;
            env.set_field_float(e, 2, v)?;
            return void(env);
        }
        if same(env, name, env.string(2)[0]) && c >= 2.0 {
            let body = env.field(e, F_BODY)?;
            let v = number(env, 1.0)?;
            env.set_field_float(body, 3, v)?;
            return void(env);
        }
        if same(env, name, env.string(3)[0]) && c >= 4.0 {
            for (k, field) in [(1.0, 4), (2.0, 5), (3.0, 6)] {
                let v = number(env, k)?;
                env.set_field_float(e, field, v)?;
            }
            return void(env);
        }
        if c < 4.0 {
            env.call(3, &[env.string(4), line, env.string(5)])?;
            env.set_global_float(0, 1.0);
            return void(env);
        }
        let anim = [number(env, 1.0)?, number(env, 2.0)?, number(env, 3.0)?];
        if same(env, name, env.string(6)[0]) {
            let body = env.field(e, F_BODY)?;
            env.call(4, &[ent(body), vec3(anim)])?;
            return void(env);
        }
        for k in 0..ANIM_NAMES.len() {
            if same(env, name, env.string(S_ANIM + k)[0]) {
                env.set_field_vec(e, F_ANIM + k, anim)?;
                return void(env);
            }
        }
        env.set_global_float(0, 1.0);
        env.call(3, &[env.string(7), s(name), env.string(8)])?;
        void(env)
    }),
};

/// The fields each line of a `.q3animations` file sets, by their place
/// in [`PLAYER_BODY_ANIMATION_Q3_LOAD`]'s fields: death 1, dead 1, death
/// 2, dead 2, none for death and dead 3, gesture, attack, attack 2, drop
/// (the draw); the raise (10) and the crouched walk (13) are special;
/// stand, none for stand 2, walk, run, back, none for swim, jump, none
/// for land, jump back, none for land back, idle, crouched idle.
const Q3_LINES: [&[usize]; 24] = [
    &[0], &[1], &[2], &[3], &[], &[], &[4], &[5], &[6], &[7], &[], &[9], &[], &[],
    &[11, 12, 13, 14], &[15], &[16, 17, 18, 19, 20], &[], &[21], &[], &[22], &[], &[23], &[24, 25],
];

/// `void(entity e, string _model) player_body_animation_q3_load`: `e`'s
/// animations from the model's Quake 3 `.q3animations` file, its lines
/// of numbers in the Quake 3 order (deaths, gestures, attacks, the legs'
/// moves, with the legs' frames shifted back after their first).
pub(super) const PLAYER_BODY_ANIMATION_Q3_LOAD: Rule = Rule {
    function: "player_body_animation_q3_load",
    cvar: "sv_rust_body_files",
    code: 0xd157567aa05fae0a,
    parms: &[1, 1],
    returns: 0,
    fields: &[
        "anim_die1",
        "anim_dead1",
        "anim_die2",
        "anim_dead2",
        "anim_taunt",
        "anim_shoot",
        "anim_melee",
        "anim_draw",
        "anim_draw_y",
        "anim_stand",
        "anim_duckwalk",
        "anim_strafeleft",
        "anim_straferight",
        "anim_forwardright",
        "anim_forwardleft",
        "anim_run",
        "anim_runbackwards",
        "anim_backleft",
        "anim_backright",
        "anim_pain1",
        "anim_pain2",
        "anim_jump",
        "anim_melee2",
        "anim_idle",
        "anim_duckidle",
        "anim_duckjump",
    ],
    globals: &[],
    calls: &["vm_strcat", "fopen", "fgets", "vm_strstrofs", "vm_substring", "tokenize_console", "argv", "vm_stof", "fclose"],
    strings: &[".q3animations", "//", "0123456789"],
    run: RuleRun::Acts(|env, a| {
        const C_STRSTROFS: usize = 3;
        const C_SUBSTRING: usize = 4;
        const C_ARGV: usize = 6;
        const C_STOF: usize = 7;
        let e = a[0][0];
        let name = env.call(0, &[a[1], env.string(0)])?;
        let file = env.call(1, &[name, arg(FILE_READ)])?;
        let mut line_no = 0.0f32;
        let mut legshift = 0.0f32;
        if f(file) < 0.0 {
            return void(env);
        }
        loop {
            let mut line = env.call(2, &[file])?;
            if !Vm::truth(line[0]) {
                break;
            }
            let c = f(env.call(C_STRSTROFS, &[line, env.string(1), arg(0.0)])?);
            if c >= 0.0 {
                line = env.call(C_SUBSTRING, &[line, arg(0.0), arg(c)])?;
            }
            let c = f(env.call(5, &[line])?);
            if c <= 0.0 {
                continue;
            }
            let arg0 = env.call(C_ARGV, &[arg(0.0)])?;
            if c < 4.0 {
                continue;
            }
            let first = env.call(C_SUBSTRING, &[arg0, arg(0.0), arg(1.0)])?;
            if f(env.call(C_STRSTROFS, &[env.string(2), first, arg(0.0)])?) < 0.0 {
                continue;
            }
            let x = f(env.call(C_STOF, &[arg0])?) - legshift;
            let word = env.call(C_ARGV, &[arg(1.0)])?;
            let y = f(env.call(C_STOF, &[word])?);
            let word = env.call(C_ARGV, &[arg(3.0)])?;
            let z = f(env.call(C_STOF, &[word])?);
            let mut v = [x, y, z];
            let targets: &[usize] = if line_no >= 0.0 && line_no < Q3_LINES.len() as f32 && line_no == line_no.floor() { Q3_LINES[line_no as usize] } else { &[] };
            if line_no == 10.0 {
                let draw = env.field_float(e, 8)? + y;
                env.set_field_float(e, 8, draw)?;
            } else if line_no == 13.0 {
                legshift = x - env.field_float(e, 4)?;
                v[0] = x - legshift;
                env.set_field_vec(e, 10, v)?;
            }
            for &k in targets {
                env.set_field_vec(e, k, v)?;
            }
            line_no += 1.0;
        }
        env.call(8, &[file])?;
        void(env)
    }),
};
