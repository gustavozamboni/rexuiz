//! Powerups (`server/powerup.qc`): each player's shield, strength,
//! invisibility, speed and akimbo, counted down every frame, their
//! effects on damage, speed, rate of fire and visibility, and their drop
//! at death. Switched by `sv_rust_powerups`; the spawn functions and the
//! precaches stay in the QuakeC.

use super::{arg, ent, float, vec3};
use crate::vm::{Rule, RuleEnv, RuleRun, Vm};
use rexuiz_game::quakec::{bitand, bitor, sub};

/// `VM_CLIENTTYPE_REAL`.
const CLIENTTYPE_REAL: f32 = 1.0;
/// `PRINT_INFO`.
const PRINT_INFO: f32 = 1.0;
/// `CHAN_AUTO`, `VOL_BASE`, `ATTN_NORM`: constants the program folds.
const CHAN_AUTO: f32 = 0.0;
const VOL_BASE: f32 = 0.7;
const ATTN_NORM: f32 = 0.5;

/// `powerup_countdown` (`server/powerup.qc`): a person hears `samp`
/// each of the last 6 seconds before `finished` (when the second's
/// floor changes this frame).
pub(super) const POWERUP_COUNTDOWN: Rule = Rule {
    function: "powerup_countdown",
    cvar: "sv_rust_powerups",
    code: 0xe98ef3b2cd137bae,
    parms: &[1, 1],
    returns: 0,
    fields: &[],
    globals: &["self", "time", "frametime"],
    calls: &["clienttype", "floor", "vm_sound"],
    strings: &[],
    run: RuleRun::Acts(powerup_countdown),
};

/// `void(float finished, string samp)`.
fn powerup_countdown(env: &mut RuleEnv, args: &[[u32; 3]]) -> anyhow::Result<Option<[u32; 3]>> {
    const G_SELF: usize = 0;
    const G_TIME: usize = 1;
    const G_FRAMETIME: usize = 2;
    const F_CLIENTTYPE: usize = 0;
    const F_FLOOR: usize = 1;
    const F_SOUND: usize = 2;
    let finished = f32::from_bits(args[0][0]);
    let done = Ok(Some([env.vm.globals[0]; 3]));
    if f32::from_bits(env.call(F_CLIENTTYPE, &[ent(env.global(G_SELF))])?[0]) != CLIENTTYPE_REAL {
        return done;
    }
    let before = f32::from_bits(env.call(F_FLOOR, &[arg(finished - env.global_float(G_TIME) - env.global_float(G_FRAMETIME))])?[0]);
    let now = f32::from_bits(env.call(F_FLOOR, &[arg(finished - env.global_float(G_TIME))])?[0]);
    if before != now && finished - env.global_float(G_TIME) < 6.0 {
        env.call(F_SOUND, &[ent(env.global(G_SELF)), arg(CHAN_AUTO), args[1], arg(VOL_BASE), arg(ATTN_NORM)])?;
    }
    Ok(Some([env.vm.globals[0]; 3]))
}

/// How a powerup's effect rule clears its item bit once worn off.
#[derive(Clone, Copy)]
enum Clear {
    /// `items = items - (items & bit)`, in floats.
    Subtract,
    /// `items &= ~bit`, in integers.
    Mask,
}

/// One powerup's per-frame effect: with its item, the countdown, its
/// glow (`effects`, if any), and the item lost past `finished` (with a
/// message to a person); without, the item back while `finished` is
/// ahead (with a message), or `finished` cleared a second past it (the
/// client's fade). Then the next function of the chain.
///
/// The rule's keys: fields `items`, the powerup's `*_finished`,
/// `effects`; globals `self`, `time`, the chain's next function; calls
/// `powerup_countdown`, `clienttype`, `print_to`; strings the countdown
/// sound, the worn-off message, the given message, "".
fn powerup_effects(env: &mut RuleEnv, bit: i32, glow: Option<i32>, clear: Clear) -> anyhow::Result<Option<[u32; 3]>> {
    const ITEMS: usize = 0;
    const FINISHED: usize = 1;
    const EFFECTS: usize = 2;
    const G_SELF: usize = 0;
    const G_TIME: usize = 1;
    const G_NEXT: usize = 2;
    const F_COUNTDOWN: usize = 0;
    const F_CLIENTTYPE: usize = 1;
    const F_PRINT_TO: usize = 2;
    const S_SOUND: usize = 0;
    const S_OFF: usize = 1;
    const S_ON: usize = 2;
    const S_EMPTY: usize = 3;
    let say = |env: &mut RuleEnv, text: usize| -> anyhow::Result<()> {
        let me = env.global(G_SELF);
        if f32::from_bits(env.call(F_CLIENTTYPE, &[ent(me)])?[0]) == CLIENTTYPE_REAL {
            let empty = env.string(S_EMPTY);
            let text = env.string(text);
            env.call(F_PRINT_TO, &[ent(env.global(G_SELF)), arg(PRINT_INFO), text, empty, empty, empty])?;
        }
        Ok(())
    };
    let me = env.global(G_SELF);
    if bitand(env.field_float(me, ITEMS)?, bit) != 0.0 {
        let finished = env.field(me, FINISHED)?;
        let sound = env.string(S_SOUND);
        env.call(F_COUNTDOWN, &[[finished, 0, 0], sound])?;
        let me = env.global(G_SELF);
        if let Some(glow) = glow {
            let effects = bitor(env.field_float(me, EFFECTS)?, glow);
            env.set_field_float(me, EFFECTS, effects)?;
        }
        if env.global_float(G_TIME) > env.field_float(me, FINISHED)? {
            let items = env.field_float(me, ITEMS)?;
            let items = match clear {
                Clear::Subtract => items - bitand(items, bit),
                Clear::Mask => bitand(items, !bit),
            };
            env.set_field_float(me, ITEMS, items)?;
            say(env, S_OFF)?;
        }
    } else if env.field_true(me, FINISHED)? {
        if env.global_float(G_TIME) < env.field_float(me, FINISHED)? {
            let items = bitor(env.field_float(me, ITEMS)?, bit);
            env.set_field_float(me, ITEMS, items)?;
            say(env, S_ON)?;
        } else if env.global_float(G_TIME) > env.field_float(me, FINISHED)? + 1.0 {
            env.set_field_float(me, FINISHED, 0.0)?;
        }
    }
    env.call_function(env.global(G_NEXT) as usize, &[])?;
    Ok(Some([env.vm.globals[0]; 3]))
}

/// The calls and the first string of the effect rules.
const EFFECT_CALLS: &[&str] = &["powerup_countdown", "clienttype", "print_to"];

/// `powerup_invincible_player_effects` (`server/powerup.qc`): the shield
/// (`ITEM_INVINCIBLE`, `invincible_finished`), glowing red, additive and
/// bright. See `powerup_effects`.
pub(super) const POWERUP_INVINCIBLE_PLAYER_EFFECTS: Rule = Rule {
    function: "powerup_invincible_player_effects",
    cvar: "sv_rust_powerups",
    code: 0x5f0649fa1d778826,
    parms: &[],
    returns: 0,
    fields: &["items", "invincible_finished", "effects"],
    globals: &["self", "time", "powerup_invincible_player_effects_next"],
    calls: EFFECT_CALLS,
    strings: &["misc/poweroff.wav", "^3Shield has worn off", "^3Shield surrounds you", ""],
    run: RuleRun::Acts(|env, _| powerup_effects(env, 16384, Some(672), Clear::Subtract)),
};

/// `powerup_strength_player_effects` (`server/powerup.qc`): strength
/// (`ITEM_STRENGTH`, `strength_finished`), glowing blue, additive and
/// bright. See `powerup_effects`.
pub(super) const POWERUP_STRENGTH_PLAYER_EFFECTS: Rule = Rule {
    function: "powerup_strength_player_effects",
    cvar: "sv_rust_powerups",
    code: 0xdc5c13fbdba40812,
    parms: &[],
    returns: 0,
    fields: &["items", "strength_finished", "effects"],
    globals: &["self", "time", "powerup_strength_player_effects_next"],
    calls: EFFECT_CALLS,
    strings: &["misc/poweroff.wav", "^3Strength has worn off", "^3Strength infuses your weapons with devastating power", ""],
    run: RuleRun::Acts(|env, _| powerup_effects(env, 4194304, Some(608), Clear::Subtract)),
};

/// `powerup_akimbo_player_effects` (`server/powerup.qc`): akimbo
/// (`ITEM_AKIMBO`, `akimbo_finished`), no glow. See `powerup_effects`.
pub(super) const POWERUP_AKIMBO_PLAYER_EFFECTS: Rule = Rule {
    function: "powerup_akimbo_player_effects",
    cvar: "sv_rust_powerups",
    code: 0xd8778101671a4409,
    parms: &[],
    returns: 0,
    fields: &["items", "akimbo_finished", "effects"],
    globals: &["self", "time", "powerup_akimbo_player_effects_next"],
    calls: EFFECT_CALLS,
    strings: &["misc/poweroff.wav", "^3Akimbo has worn off", "^3Akimbo: double gun, double fun", ""],
    run: RuleRun::Acts(|env, _| powerup_effects(env, 64, None, Clear::Subtract)),
};

/// `powerup_speed_player_effects` (`server/powerup.qc`): speed
/// (`ITEM_SPEED`, `speed_finished`), no glow. See `powerup_effects`.
pub(super) const POWERUP_SPEED_PLAYER_EFFECTS: Rule = Rule {
    function: "powerup_speed_player_effects",
    cvar: "sv_rust_powerups",
    code: 0x8bcbfe1786d1a343,
    parms: &[],
    returns: 0,
    fields: &["items", "speed_finished", "effects"],
    globals: &["self", "time", "powerup_speed_player_effects_next"],
    calls: EFFECT_CALLS,
    strings: &["misc/poweroff.wav", "^3Speed has worn off", "^3You are on speed", ""],
    run: RuleRun::Acts(|env, _| powerup_effects(env, 1048576, None, Clear::Subtract)),
};

/// `powerup_invisibility_player_effects` (`server/powerup.qc`):
/// invisibility (`ITEM_INVISIBILITY`, `invisibility_finished`), no glow,
/// the item cleared by a mask. See `powerup_effects`.
pub(super) const POWERUP_INVISIBILITY_PLAYER_EFFECTS: Rule = Rule {
    function: "powerup_invisibility_player_effects",
    cvar: "sv_rust_powerups",
    code: 0x20391c84077bfad2,
    parms: &[],
    returns: 0,
    fields: &["items", "invisibility_finished", "effects"],
    globals: &["self", "time", "powerup_invisibility_player_effects_next"],
    calls: EFFECT_CALLS,
    strings: &["misc/poweroff.wav", "^3Invisibility has worn off", "^3You are invisible", ""],
    run: RuleRun::Acts(|env, _| powerup_effects(env, 524288, None, Clear::Mask)),
};

/// `powerup_invincible_damage_mods_set` (`server/powerup.qc`): a
/// shielded target takes `g_balance_powerup_invincible_takehurtdamage`
/// of a hurt trigger's damage, `g_balance_powerup_invincible_takedamage`
/// of the rest, none of slime's and lava's; then the chain's next.
pub(super) const POWERUP_INVINCIBLE_DAMAGE_MODS_SET: Rule = Rule {
    function: "powerup_invincible_damage_mods_set",
    cvar: "sv_rust_powerups",
    code: 0x0e9cc1c9249e139d,
    parms: &[1, 1, 1],
    returns: 0,
    fields: &["items"],
    globals: &[
        "DEATH_HURTTRIGGER",
        "plugin_chain_damage_mod",
        "g_balance_powerup_invincible_takehurtdamage",
        "g_balance_powerup_invincible_takedamage",
        "DEATH_SLIME",
        "DEATH_LAVA",
        "powerup_invincible_damage_mods_set_next",
    ],
    calls: &[],
    strings: &[],
    run: RuleRun::Acts(powerup_invincible_damage_mods_set),
};

/// `void(entity targ, entity attacker, float deathtype)`.
fn powerup_invincible_damage_mods_set(env: &mut RuleEnv, args: &[[u32; 3]]) -> anyhow::Result<Option<[u32; 3]>> {
    const ITEMS: usize = 0;
    const G_HURTTRIGGER: usize = 0;
    const G_MOD: usize = 1;
    const G_TAKEHURT: usize = 2;
    const G_TAKE: usize = 3;
    const G_SLIME: usize = 4;
    const G_LAVA: usize = 5;
    const G_NEXT: usize = 6;
    /// `ITEM_INVINCIBLE`.
    const INVINCIBLE: i32 = 16384;
    let deathtype = f32::from_bits(args[2][0]);
    if bitand(env.field_float(args[0][0], ITEMS)?, INVINCIBLE) != 0.0 {
        if deathtype == env.global_float(G_HURTTRIGGER) {
            env.set_global_float(G_MOD, env.global_float(G_MOD) * env.global_float(G_TAKEHURT));
        } else {
            env.set_global_float(G_MOD, env.global_float(G_MOD) * env.global_float(G_TAKE));
            if deathtype == env.global_float(G_SLIME) || deathtype == env.global_float(G_LAVA) {
                env.set_global_float(G_MOD, 0.0);
            }
        }
    }
    env.call_function(env.global(G_NEXT) as usize, &[args[0], args[1], args[2]])?;
    Ok(Some([env.vm.globals[0]; 3]))
}

/// `powerup_strength_damage_mods_set` (`server/powerup.qc`): an attacker
/// with strength multiplies the damage and the force, by
/// `g_balance_powerup_strength_selfdamage` and `_selfforce` on itself,
/// by `g_balance_powerup_strength_damage` and `_force` on others; then
/// the chain's next.
pub(super) const POWERUP_STRENGTH_DAMAGE_MODS_SET: Rule = Rule {
    function: "powerup_strength_damage_mods_set",
    cvar: "sv_rust_powerups",
    code: 0x7bfb652f74c82376,
    parms: &[1, 1, 1],
    returns: 0,
    fields: &["items"],
    globals: &[
        "plugin_chain_damage_mod",
        "plugin_chain_damage_mod_force",
        "g_balance_powerup_strength_selfdamage",
        "g_balance_powerup_strength_selfforce",
        "g_balance_powerup_strength_damage",
        "g_balance_powerup_strength_force",
        "powerup_strength_damage_mods_set_next",
    ],
    calls: &[],
    strings: &[],
    run: RuleRun::Acts(powerup_strength_damage_mods_set),
};

/// `void(entity targ, entity attacker, float deathtype)`.
fn powerup_strength_damage_mods_set(env: &mut RuleEnv, args: &[[u32; 3]]) -> anyhow::Result<Option<[u32; 3]>> {
    const ITEMS: usize = 0;
    const G_MOD: usize = 0;
    const G_FORCE: usize = 1;
    const G_SELFDAMAGE: usize = 2;
    const G_SELFFORCE: usize = 3;
    const G_DAMAGE: usize = 4;
    const G_FORCE_FACTOR: usize = 5;
    const G_NEXT: usize = 6;
    /// `ITEM_STRENGTH`.
    const STRENGTH: i32 = 4194304;
    let (targ, attacker) = (args[0][0], args[1][0]);
    if bitand(env.field_float(attacker, ITEMS)?, STRENGTH) != 0.0 {
        let (damage, force) = if targ == attacker { (G_SELFDAMAGE, G_SELFFORCE) } else { (G_DAMAGE, G_FORCE_FACTOR) };
        env.set_global_float(G_MOD, env.global_float(G_MOD) * env.global_float(damage));
        env.set_global_float(G_FORCE, env.global_float(G_FORCE) * env.global_float(force));
    }
    env.call_function(env.global(G_NEXT) as usize, &[args[0], args[1], args[2]])?;
    Ok(Some([env.vm.globals[0]; 3]))
}

/// `powerup_strength_weapon_setup_shotdir_hanlde` (`server/powerup.qc`):
/// a shot with a sound by a player with strength also plays
/// `weapons/strength_fire.wav`; the chain's next gives the result.
pub(super) const POWERUP_STRENGTH_SHOT: Rule = Rule {
    function: "powerup_strength_weapon_setup_shotdir_hanlde",
    cvar: "sv_rust_powerups",
    code: 0x00e6150ee6cd2191,
    parms: &[1, 3, 1],
    returns: 1,
    fields: &["items"],
    globals: &["powerup_strength_weapon_setup_shotdir_hanlde_next"],
    calls: &["vm_sound"],
    strings: &["", "weapons/strength_fire.wav"],
    run: RuleRun::Acts(powerup_strength_shot),
};

/// `float(entity e, vector v, string snd)`.
fn powerup_strength_shot(env: &mut RuleEnv, args: &[[u32; 3]]) -> anyhow::Result<Option<[u32; 3]>> {
    const ITEMS: usize = 0;
    const G_NEXT: usize = 0;
    const F_SOUND: usize = 0;
    const S_EMPTY: usize = 0;
    const S_FIRE: usize = 1;
    /// `ITEM_STRENGTH`.
    const STRENGTH: i32 = 4194304;
    let e = args[0][0];
    let snd = args[2][0];
    // `NE_S`: compares the texts.
    if env.vm.string(snd as i32) != env.vm.string(env.string(S_EMPTY)[0] as i32) && bitand(env.field_float(e, ITEMS)?, STRENGTH) != 0.0 {
        let fire = env.string(S_FIRE);
        env.call(F_SOUND, &[ent(e), arg(CHAN_AUTO), fire, arg(VOL_BASE), arg(ATTN_NORM)])?;
    }
    let r = env.call_function(env.global(G_NEXT) as usize, &[args[0], args[1], args[2]])?;
    Ok(Some([r[0], 0, 0]))
}

/// `powerup_speed_weapon_rate_factor` (`server/powerup.qc`): with speed,
/// the chain's next rate factor times 0.666.
pub(super) const POWERUP_SPEED_RATE_FACTOR: Rule = Rule {
    function: "powerup_speed_weapon_rate_factor",
    cvar: "sv_rust_powerups",
    code: 0xd2d914b11d53ea2f,
    parms: &[],
    returns: 1,
    fields: &["speed_finished"],
    globals: &["self", "time", "powerup_speed_weapon_rate_factor_next"],
    calls: &[],
    strings: &[],
    run: RuleRun::Acts(|env, _| speed_factor(env, 0.666)),
};

/// `powerup_speed_max_speed_mod` (`server/powerup.qc`): with speed, the
/// chain's next maximum speed factor times 1.3.
pub(super) const POWERUP_SPEED_MAX_SPEED_MOD: Rule = Rule {
    function: "powerup_speed_max_speed_mod",
    cvar: "sv_rust_powerups",
    code: 0xd439adcdd51d8f49,
    parms: &[],
    returns: 1,
    fields: &["speed_finished"],
    globals: &["self", "time", "powerup_speed_physics_max_speed_mod_next"],
    calls: &[],
    strings: &[],
    run: RuleRun::Acts(|env, _| speed_factor(env, 1.3)),
};

/// While `self` has speed (`time < speed_finished`), the chain's next
/// result times `factor`, else that result.
fn speed_factor(env: &mut RuleEnv, factor: f32) -> anyhow::Result<Option<[u32; 3]>> {
    const SPEED_FINISHED: usize = 0;
    const G_SELF: usize = 0;
    const G_TIME: usize = 1;
    const G_NEXT: usize = 2;
    let fast = env.global_float(G_TIME) < env.field_float(env.global(G_SELF), SPEED_FINISHED)?;
    let r = env.call_function(env.global(G_NEXT) as usize, &[])?[0];
    Ok(if fast { float(f32::from_bits(r) * factor) } else { Some([r, 0, 0]) })
}

/// `powerup_invisibility_player_alpha_mod` (`server/powerup.qc`): an
/// invisible player is seen at 5% of `dalpha`, not at all past
/// `g_powerup_invisibility_full_distance` (when set); the chain's next
/// gives the result.
pub(super) const POWERUP_INVISIBILITY_ALPHA_MOD: Rule = Rule {
    function: "powerup_invisibility_player_alpha_mod",
    cvar: "sv_rust_powerups",
    code: 0x86abd90f21ae5c0b,
    parms: &[1, 1, 1],
    returns: 1,
    fields: &["invisibility_finished", "origin"],
    globals: &["time", "g_powerup_invisibility_full_distance", "powerup_invisibility_player_alpha_mod_next"],
    calls: &["vlen"],
    strings: &[],
    run: RuleRun::Acts(powerup_invisibility_alpha_mod),
};

/// `float(entity plr, entity viewer, float dalpha)`.
fn powerup_invisibility_alpha_mod(env: &mut RuleEnv, args: &[[u32; 3]]) -> anyhow::Result<Option<[u32; 3]>> {
    const FINISHED: usize = 0;
    const ORIGIN: usize = 1;
    const G_TIME: usize = 0;
    const G_FULL_DISTANCE: usize = 1;
    const G_NEXT: usize = 2;
    const F_VLEN: usize = 0;
    let (plr, viewer) = (args[0][0], args[1][0]);
    let mut dalpha = args[2][0];
    if env.global_float(G_TIME) < env.field_float(plr, FINISHED)? {
        let far = env.global_true(G_FULL_DISTANCE) && {
            let d = sub(env.field_vec(plr, ORIGIN)?, env.field_vec(viewer, ORIGIN)?);
            f32::from_bits(env.call(F_VLEN, &[vec3(d)])?[0]) > env.global_float(G_FULL_DISTANCE)
        };
        dalpha = if far { 0.0f32.to_bits() } else { (f32::from_bits(dalpha) * 0.05).to_bits() };
    }
    let r = env.call_function(env.global(G_NEXT) as usize, &[ent(plr), ent(viewer), [dalpha, 0, 0]])?;
    Ok(Some([r[0], 0, 0]))
}

/// `powerup_drop` (`server/powerup.qc`): a powerup the player
/// (`self`) still has (its field `powerupfield` ahead of `time`) is
/// spawned at its origin as a "droppedpowerup" by `spawnfunc` (with
/// `self` the new entity), keeping the time left, unless the spawn
/// function removed it.
pub(super) const POWERUP_DROP: Rule = Rule {
    function: "powerup_drop",
    cvar: "sv_rust_powerups",
    code: 0x678ffc9f6c8c48c6,
    parms: &[1, 1],
    returns: 0,
    fields: &["classname", "origin"],
    globals: &["self", "time"],
    calls: &["spawn", "setorigin", "wasfreed"],
    strings: &["droppedpowerup"],
    run: RuleRun::Acts(powerup_drop),
};

/// `void(.float powerupfield, void(void) spawnfunc)`.
fn powerup_drop(env: &mut RuleEnv, args: &[[u32; 3]]) -> anyhow::Result<Option<[u32; 3]>> {
    const CLASSNAME: usize = 0;
    const ORIGIN: usize = 1;
    const G_SELF: usize = 0;
    const G_TIME: usize = 1;
    const F_SPAWN: usize = 0;
    const F_SETORIGIN: usize = 1;
    const F_WASFREED: usize = 2;
    const S_DROPPED: usize = 0;
    let (field, spawnfunc) = (args[0][0], args[1][0]);
    let done = Ok(Some([env.vm.globals[0]; 3]));
    let value = |env: &RuleEnv, e: u32| -> anyhow::Result<f32> { Ok(f32::from_bits(env.field_by_ofs(e, field)?.unwrap_or(0))) };
    if !(value(env, env.global(G_SELF))? > env.global_float(G_TIME)) {
        return done;
    }
    let e = env.call(F_SPAWN, &[])?[0];
    let dropped = env.string(S_DROPPED)[0];
    env.set_field(e, CLASSNAME, dropped)?;
    let origin = env.field_vector(env.global(G_SELF), ORIGIN)?;
    env.call(F_SETORIGIN, &[ent(e), origin])?;
    let oldself = env.global(G_SELF);
    env.set_global(G_SELF, e);
    env.call_function(spawnfunc as usize, &[])?;
    env.set_global(G_SELF, oldself);
    if Vm::truth(env.call(F_WASFREED, &[ent(e)])?[0]) {
        return Ok(Some([env.vm.globals[0]; 3]));
    }
    let left = value(env, env.global(G_SELF))? - env.global_float(G_TIME);
    env.set_field_by_ofs(e, field, left.to_bits())?;
    Ok(Some([env.vm.globals[0]; 3]))
}

/// `powerup_player_clear` (`server/powerup.qc`): at death (`killed`),
/// each droppable powerup (`g_powerup_*_droppable`) is dropped
/// (`powerup_drop` with `item_spawnfunc_for` its name); then all of
/// `self`'s powerups end, and the chain's next.
pub(super) const POWERUP_PLAYER_CLEAR: Rule = Rule {
    function: "powerup_player_clear",
    cvar: "sv_rust_powerups",
    code: 0xe3d0958afb160e28,
    parms: &[1],
    returns: 0,
    fields: &["strength_finished", "invincible_finished", "invisibility_finished", "speed_finished", "akimbo_finished"],
    globals: &[
        "self",
        "g_powerup_strength_droppable",
        "g_powerup_shield_droppable",
        "g_powerup_invisibility_droppable",
        "g_powerup_speed_droppable",
        "g_powerup_akimbo_droppable",
        "powerup_player_clear_next",
    ],
    calls: &["item_spawnfunc_for", "powerup_drop"],
    strings: &["strength", "invincible", "invisibility", "speed", "akimbo"],
    run: RuleRun::Acts(powerup_player_clear),
};

/// `void(float killed)`.
fn powerup_player_clear(env: &mut RuleEnv, args: &[[u32; 3]]) -> anyhow::Result<Option<[u32; 3]>> {
    const STRENGTH: usize = 0;
    const INVINCIBLE: usize = 1;
    const INVISIBILITY: usize = 2;
    const SPEED: usize = 3;
    const AKIMBO: usize = 4;
    const G_SELF: usize = 0;
    const G_NEXT: usize = 6;
    const F_SPAWNFUNC_FOR: usize = 0;
    const F_DROP: usize = 1;
    // (droppable global, item name, field), in the QuakeC's order.
    const DROPS: [(usize, usize, usize); 5] = [(1, 0, STRENGTH), (2, 1, INVINCIBLE), (3, 2, INVISIBILITY), (4, 3, SPEED), (5, 4, AKIMBO)];
    if Vm::truth(args[0][0]) {
        for (droppable, name, field) in DROPS {
            if env.global_true(droppable) {
                let name = env.string(name);
                let spawnfunc = env.call(F_SPAWNFUNC_FOR, &[name])?[0];
                let ofs = env.field_ofs(field);
                env.call(F_DROP, &[[ofs, 0, 0], [spawnfunc, 0, 0]])?;
            }
        }
    }
    for field in [INVINCIBLE, INVISIBILITY, STRENGTH, SPEED, AKIMBO] {
        env.set_field_float(env.global(G_SELF), field, 0.0)?;
    }
    env.call_function(env.global(G_NEXT) as usize, &[args[0]])?;
    Ok(Some([env.vm.globals[0]; 3]))
}

/// `void(string itemname) powerup_precache`: a powerup's item spawned
/// once (as `"precache"`, not dropped to the floor) so that its spawn
/// function loads its model and sound, then removed if it is still
/// there. Switched by `sv_rust_powerup_init`, with the five
/// `powerup_*_init`.
pub(super) const POWERUP_PRECACHE: Rule = Rule {
    function: "powerup_precache",
    cvar: "sv_rust_powerup_init",
    code: 0x155dfb035fc39dbd,
    parms: &[1],
    returns: 0,
    fields: &["classname", "noalign"],
    globals: &["self"],
    calls: &["spawn", "item_spawnfunc_for", "wasfreed", "stdproc_remove_entity"],
    strings: &["precache"],
    run: RuleRun::Acts(powerup_precache),
};

fn powerup_precache(env: &mut RuleEnv, args: &[[u32; 3]]) -> anyhow::Result<Option<[u32; 3]>> {
    const CLASSNAME: usize = 0;
    const NOALIGN: usize = 1;
    const G_SELF: usize = 0;
    const F_SPAWN: usize = 0;
    const F_SPAWNFUNC_FOR: usize = 1;
    const F_WASFREED: usize = 2;
    const F_REMOVE: usize = 3;
    const S_PRECACHE: usize = 0;
    let oldself = env.global(G_SELF);
    let item = env.call(F_SPAWN, &[])?[0];
    env.set_global(G_SELF, item);
    let done = (|| -> anyhow::Result<()> {
        env.set_field(item, CLASSNAME, env.string(S_PRECACHE)[0])?;
        env.set_field_float(item, NOALIGN, 1.0)?;
        let spawnfunc = env.call(F_SPAWNFUNC_FOR, &[args[0]])?[0];
        env.call_function(spawnfunc as usize, &[])?;
        let me = env.global(G_SELF);
        if !Vm::truth(env.call(F_WASFREED, &[ent(me)])?[0]) {
            let me = env.global(G_SELF);
            env.call(F_REMOVE, &[ent(me)])?;
        }
        Ok(())
    })();
    env.set_global(G_SELF, oldself);
    done?;
    Ok(Some([env.vm.globals[0]; 3]))
}

/// What a `powerup_*_init` does besides its plugin chains, in the
/// QuakeC's order: the `powerups` DLC required first, its stat
/// (`addstat(stat, STAT_FLOAT, finished)`) before or after the chains,
/// and one more call after the precache (the strength's fire sound,
/// akimbo's common setup).
struct PowerupKind {
    dlc: bool,
    stat: f32,
    stat_first: bool,
    /// `precache_sound(strings.2)` (`Some(false)`) or a call without
    /// arguments (`Some(true)`), the rule's call 4.
    extra: Option<bool>,
    /// How many `(chain, next)` global pairs follow the done flag, their
    /// functions from call 5 on.
    chains: usize,
}

/// A `powerup_*_init`: once a map, `powerup_init`, the powerup's item
/// precached (`powerup_precache`, its name the rule's string 0), its
/// stat sent to the clients, its functions hooked on the plugin chains
/// (each chain's function kept as the next one). The rule's lists:
/// globals the done flag then the chains' `(chain, next)` pairs; field
/// 0 the powerup's `*_finished`; calls `powerup_init`,
/// `powerup_precache`, `addstat`, `dlc_require`, the extra call, then
/// the chains' functions; strings the item's name, `"powerups"`, and
/// the extra sound.
fn powerup_kind_init(env: &mut RuleEnv, kind: &PowerupKind) -> anyhow::Result<Option<[u32; 3]>> {
    const G_DONE: usize = 0;
    const F_INIT: usize = 0;
    const F_PRECACHE: usize = 1;
    const F_ADDSTAT: usize = 2;
    const F_DLC: usize = 3;
    const F_EXTRA: usize = 4;
    const F_CHAINS: usize = 5;
    const S_NAME: usize = 0;
    const S_DLC: usize = 1;
    const S_SOUND: usize = 2;
    /// `STAT_FLOAT`.
    const STAT_FLOAT: f32 = 8.0;
    if Vm::truth(env.global(G_DONE)) {
        return Ok(Some([env.vm.globals[0]; 3]));
    }
    env.set_global_float(G_DONE, 1.0);
    if kind.dlc {
        env.call(F_DLC, &[env.string(S_DLC)])?;
    }
    env.call(F_INIT, &[])?;
    env.call(F_PRECACHE, &[env.string(S_NAME)])?;
    match kind.extra {
        Some(false) => {
            env.call(F_EXTRA, &[env.string(S_SOUND)])?;
        }
        Some(true) => {
            env.call(F_EXTRA, &[])?;
        }
        None => {}
    }
    let stat = |env: &mut RuleEnv| -> anyhow::Result<()> {
        env.call(F_ADDSTAT, &[arg(kind.stat), arg(STAT_FLOAT), [env.field_ofs(0), 0, 0]])?;
        Ok(())
    };
    if kind.stat_first {
        stat(env)?;
    }
    for i in 0..kind.chains {
        let (chain, next) = (1 + 2 * i, 2 + 2 * i);
        env.set_global(next, env.global(chain));
        let f = env.function(F_CHAINS + i);
        env.set_global(chain, f);
    }
    if !kind.stat_first {
        stat(env)?;
    }
    Ok(Some([env.vm.globals[0]; 3]))
}

/// `powerup_invincible_init`: the shield (`STAT_INVINCIBLE_FINISHED`
/// 37), on the effects' and damage's chains.
pub(super) const POWERUP_INVINCIBLE_INIT: Rule = Rule {
    function: "powerup_invincible_init",
    cvar: "sv_rust_powerup_init",
    code: 0xd9be1084c241204b,
    parms: &[],
    returns: 0,
    fields: &["invincible_finished"],
    globals: &[
        "powerup_invincible_init_done",
        "plugin_chain_player_effects",
        "powerup_invincible_player_effects_next",
        "plugin_chain_damage_mods_set",
        "powerup_invincible_damage_mods_set_next",
    ],
    calls: &["powerup_init", "powerup_precache", "addstat", "dlc_require", "precache_sound", "powerup_invincible_player_effects", "powerup_invincible_damage_mods_set"],
    strings: &["invincible", "powerups"],
    run: RuleRun::Acts(|env, _| powerup_kind_init(env, &PowerupKind { dlc: false, stat: 37.0, stat_first: true, extra: None, chains: 2 })),
};

/// `powerup_strength_init`: strength (`STAT_STRENGTH_FINISHED` 36),
/// its fire sound, on the effects', damage's and shots' chains.
pub(super) const POWERUP_STRENGTH_INIT: Rule = Rule {
    function: "powerup_strength_init",
    cvar: "sv_rust_powerup_init",
    code: 0xbe30866f6f712cba,
    parms: &[],
    returns: 0,
    fields: &["strength_finished"],
    globals: &[
        "powerup_strength_init_done",
        "plugin_chain_player_effects",
        "powerup_strength_player_effects_next",
        "plugin_chain_damage_mods_set",
        "powerup_strength_damage_mods_set_next",
        "plugin_chain_weapon_setup_shotdir_hanlde",
        "powerup_strength_weapon_setup_shotdir_hanlde_next",
    ],
    calls: &[
        "powerup_init",
        "powerup_precache",
        "addstat",
        "dlc_require",
        "precache_sound",
        "powerup_strength_player_effects",
        "powerup_strength_damage_mods_set",
        "powerup_strength_weapon_setup_shotdir_hanlde",
    ],
    strings: &["strength", "powerups", "weapons/strength_fire.wav"],
    run: RuleRun::Acts(|env, _| powerup_kind_init(env, &PowerupKind { dlc: false, stat: 36.0, stat_first: true, extra: Some(false), chains: 3 })),
};

/// `powerup_akimbo_init`: akimbo (the `powerups` DLC,
/// `akimbo_init_common`, `STAT_AKIMBO_FINISHED` 74), on the effects'
/// chain.
pub(super) const POWERUP_AKIMBO_INIT: Rule = Rule {
    function: "powerup_akimbo_init",
    cvar: "sv_rust_powerup_init",
    code: 0xd32da01d162c8aeb,
    parms: &[],
    returns: 0,
    fields: &["akimbo_finished"],
    globals: &["powerup_akimbo_init_done", "plugin_chain_player_effects", "powerup_akimbo_player_effects_next"],
    calls: &["powerup_init", "powerup_precache", "addstat", "dlc_require", "akimbo_init_common", "powerup_akimbo_player_effects"],
    strings: &["akimbo", "powerups"],
    run: RuleRun::Acts(|env, _| powerup_kind_init(env, &PowerupKind { dlc: true, stat: 74.0, stat_first: false, extra: Some(true), chains: 1 })),
};

/// `powerup_speed_init`: speed (the `powerups` DLC,
/// `STAT_SPEED_FINISHED` 38), on the top speed's, effects' and rate of
/// fire's chains.
pub(super) const POWERUP_SPEED_INIT: Rule = Rule {
    function: "powerup_speed_init",
    cvar: "sv_rust_powerup_init",
    code: 0xd801b0ba14a44b39,
    parms: &[],
    returns: 0,
    fields: &["speed_finished"],
    globals: &[
        "powerup_speed_init_done",
        "plugin_chain_physics_max_speed_mod",
        "powerup_speed_physics_max_speed_mod_next",
        "plugin_chain_player_effects",
        "powerup_speed_player_effects_next",
        "plugin_chain_weapon_rate_factor",
        "powerup_speed_weapon_rate_factor_next",
    ],
    calls: &[
        "powerup_init",
        "powerup_precache",
        "addstat",
        "dlc_require",
        "precache_sound",
        "powerup_speed_max_speed_mod",
        "powerup_speed_player_effects",
        "powerup_speed_weapon_rate_factor",
    ],
    strings: &["speed", "powerups"],
    run: RuleRun::Acts(|env, _| powerup_kind_init(env, &PowerupKind { dlc: true, stat: 38.0, stat_first: false, extra: None, chains: 3 })),
};

/// `powerup_invisibility_init`: invisibility (the `powerups` DLC,
/// `STAT_INVISIBILITY_FINISHED` 39), on the alpha's and effects'
/// chains.
pub(super) const POWERUP_INVISIBILITY_INIT: Rule = Rule {
    function: "powerup_invisibility_init",
    cvar: "sv_rust_powerup_init",
    code: 0x8b9d6c68b3aeccf3,
    parms: &[],
    returns: 0,
    fields: &["invisibility_finished"],
    globals: &[
        "powerup_invisibility_init_done",
        "plugin_chain_player_alpha_mod",
        "powerup_invisibility_player_alpha_mod_next",
        "plugin_chain_player_effects",
        "powerup_invisibility_player_effects_next",
    ],
    calls: &["powerup_init", "powerup_precache", "addstat", "dlc_require", "precache_sound", "powerup_invisibility_player_alpha_mod", "powerup_invisibility_player_effects"],
    strings: &["invisibility", "powerups"],
    run: RuleRun::Acts(|env, _| powerup_kind_init(env, &PowerupKind { dlc: true, stat: 39.0, stat_first: false, extra: None, chains: 2 })),
};
