//! The map's ammunition, armor, health and powerup items as they spawn
//! (`spawnfunc_item_*`, `server/item.qc`): each checks that its kind is
//! on, sets what it gives, then hands over to `item_start` (its model,
//! sound, respawn times, name, item bits, flags, bot rating).
//!
//! One table drives the 17 spawn functions ported; each is its own rule
//! (its own code fingerprint) under the cvar `sv_rust_item_spawn`. The
//! keys, the jet pack and the mushroom stay in QuakeC.

use super::{arg, ent};
use crate::vm::{Rule, RuleEnv, RuleRun};

/// The fields, globals, calls and strings all the spawn functions share
/// (every rule lists them all: an older program lacking one leaves them
/// all to QuakeC).
const FIELDS: &[&str] = &[
    "count",
    "modelflags",
    "customizeentityforclient",
    "ammo_rockets",
    "ammo_nails",
    "ammo_cells",
    "ammo_shells",
    "armorvalue",
    "max_armorvalue",
    "health",
    "max_health",
    "strength_finished",
    "akimbo_finished",
    "invincible_finished",
    "invisibility_finished",
    "speed_finished",
];
const COUNT: usize = 0;
const MODELFLAGS: usize = 1;
const CUSTOMIZE: usize = 2;
const AMMO_ROCKETS: usize = 3;
const AMMO_NAILS: usize = 4;
const AMMO_CELLS: usize = 5;
const AMMO_SHELLS: usize = 6;
const ARMORVALUE: usize = 7;
const MAX_ARMORVALUE: usize = 8;
const HEALTH: usize = 9;
const MAX_HEALTH: usize = 10;
const STRENGTH_FINISHED: usize = 11;
const AKIMBO_FINISHED: usize = 12;
const INVINCIBLE_FINISHED: usize = 13;
const INVISIBILITY_FINISHED: usize = 14;
const SPEED_FINISHED: usize = 15;

const GLOBALS: &[&str] = &[
    "self",
    "g_use_ammunition",
    "BOT_PICKUP_RATING_LOW",
    "BOT_PICKUP_RATING_MID",
    "BOT_PICKUP_RATING_HIGH",
    "g_pickup_respawntime_ammo",
    "g_pickup_respawntimejitter_ammo",
    "g_pickup_respawntime_powerup",
    "g_pickup_respawntimejitter_powerup",
    // 9: ammunition.
    "g_pickup_rockets",
    "g_pickup_nails",
    "g_pickup_cells",
    "g_pickup_shells",
    "sv_model_ammorockets",
    "sv_model_ammobullets",
    "sv_model_ammocells",
    "sv_model_ammoshells",
    // 17: armor.
    "g_pickup_armorsmall",
    "g_pickup_armorsmall_max",
    "g_pickup_armormedium",
    "g_pickup_armormedium_max",
    "g_pickup_armorbig",
    "g_pickup_armorbig_max",
    "g_pickup_armorlarge",
    "g_pickup_armorlarge_max",
    "sv_model_armorsmall",
    "sv_model_armormedium",
    "sv_model_armorbig",
    "sv_model_armorlarge",
    "g_pickup_respawntime_armorsmall",
    "g_pickup_respawntimejitter_armorsmall",
    "g_pickup_respawntime_armormedium",
    "g_pickup_respawntimejitter_armormedium",
    "g_pickup_respawntime_armorbig",
    "g_pickup_respawntimejitter_armorbig",
    "g_pickup_respawntime_armorlarge",
    "g_pickup_respawntimejitter_armorlarge",
    // 37: health.
    "g_pickup_healthsmall",
    "g_pickup_healthsmall_max",
    "g_pickup_healthmedium",
    "g_pickup_healthmedium_max",
    "g_pickup_healthlarge",
    "g_pickup_healthlarge_max",
    "g_pickup_healthmega",
    "g_pickup_healthmega_max",
    "sv_model_healthsmall",
    "sv_model_healthmedium",
    "sv_model_healthlarge",
    "sv_model_healthmega",
    "g_pickup_respawntime_healthsmall",
    "g_pickup_respawntimejitter_healthsmall",
    "g_pickup_respawntime_healthmedium",
    "g_pickup_respawntimejitter_healthmedium",
    "g_pickup_respawntime_healthlarge",
    "g_pickup_respawntimejitter_healthlarge",
    "g_pickup_respawntime_healthmega",
    "g_pickup_respawntimejitter_healthmega",
    // 57: powerups.
    "g_powerup_strength",
    "g_powerup_akimbo",
    "g_powerup_shield",
    "g_powerup_invisibility",
    "g_powerup_speed",
    "g_balance_powerup_strength_time",
    "g_balance_powerup_akimbo_time",
    "g_balance_powerup_invincible_time",
    "g_balance_powerup_invisibility_time",
    "g_balance_powerup_speed_time",
    "sv_model_powerupstrength",
    "sv_model_powerupinvincible",
    "sv_model_powerupinvisibility",
    "sv_model_powerupspeed",
];
/// The place of a name in [`GLOBALS`].
const fn g(name: &str) -> usize {
    let mut i = 0;
    while i < GLOBALS.len() {
        if const_eq(GLOBALS[i], name) {
            return i;
        }
        i += 1;
    }
    panic!("not in GLOBALS");
}
const fn const_eq(a: &str, b: &str) -> bool {
    let (a, b) = (a.as_bytes(), b.as_bytes());
    if a.len() != b.len() {
        return false;
    }
    let mut i = 0;
    while i < a.len() {
        if a[i] != b[i] {
            return false;
        }
        i += 1;
    }
    true
}

const CALLS: &[&str] = &[
    "remove",
    "item_start",
    "hint_add",
    "commodity_pickupevalfunc",
    "item_generic_pickupevalfunc",
    "item_glow_customize",
    "powerup_strength_init",
    "powerup_akimbo_init",
    "powerup_invincible_init",
    "powerup_invisibility_init",
    "powerup_speed_init",
    "spawnfunc_item_armor_small",
    "spawnfunc_item_armor_medium",
    "spawnfunc_item_armor_big",
    "spawnfunc_item_health_small",
    "spawnfunc_item_health_medium",
    "spawnfunc_item_health_large",
];
const F_REMOVE: usize = 0;
const F_ITEM_START: usize = 1;
const F_HINT_ADD: usize = 2;
const F_COMMODITY: usize = 3;
const F_GENERIC: usize = 4;
const F_GLOW: usize = 5;
const fn c(name: &str) -> usize {
    let mut i = 0;
    while i < CALLS.len() {
        if const_eq(CALLS[i], name) {
            return i;
        }
        i += 1;
    }
    panic!("not in CALLS");
}

const STRINGS: &[&str] = &[
    "misc/itempickup.wav",
    "models/items/a_rockets.md3",
    "rockets",
    "models/items/a_bullets.mdl",
    "bullets",
    "models/items/a_cells.md3",
    "cells",
    "models/items/a_shells.md3",
    "shells",
    "Collect armor to stay alive longer.",
    "Collect extra health to stay alive longer.",
    "models/items/g_a1.md3",
    "misc/armor1.wav",
    "5 Armor",
    "models/items/g_armormedium.md3",
    "misc/armor10.wav",
    "25 Armor",
    "models/items/g_a50.md3",
    "misc/armor17_5.wav",
    "50 Armor",
    "models/items/g_a25.md3",
    "misc/armor25.wav",
    "100 Armor",
    "models/items/g_h1.md3",
    "misc/minihealth.wav",
    "5 Health",
    "models/items/g_h25.md3",
    "misc/mediumhealth.wav",
    "25 Health",
    "models/items/g_h50.md3",
    "50 Health",
    "models/items/g_h100.md3",
    "misc/megahealth.wav",
    "100 Health",
    "models/items/g_strength.md3",
    "misc/powerup.wav",
    "Strength Powerup",
    "models/items/g_akimbo.md3",
    "Akimbo Powerup",
    "models/items/g_invincible.md3",
    "misc/powerup_shield.wav",
    "Shield",
    "models/items/g_invisibility.md3",
    "Invisibility",
    "models/items/g_speed.md3",
    "Speed",
];
const fn s(name: &str) -> usize {
    let mut i = 0;
    while i < STRINGS.len() {
        if const_eq(STRINGS[i], name) {
            return i;
        }
        i += 1;
    }
    panic!("not in STRINGS");
}

/// `ITEM_*` (`client-server/item.qh`).
const ITEM_SHELLS: f32 = 256.0;
const ITEM_NAILS: f32 = 512.0;
const ITEM_ROCKETS: f32 = 1024.0;
const ITEM_CELLS: f32 = 2048.0;
const ITEM_HEALTH: f32 = 32768.0;
const ITEM_ARMOR: f32 = 8192.0;
const ITEM_AKIMBO: f32 = 64.0;
const ITEM_INVISIBILITY: f32 = 524288.0;
const ITEM_SPEED: f32 = 1048576.0;
const ITEM_STRENGTH: f32 = 4194304.0;
const ITEM_INVINCIBLE: f32 = 16384.0;
/// `FLAG_POWERUP` (`client-server/flag.qh`).
const FLAG_POWERUP: f32 = 16384.0;
/// `MF_ROTATE` (`server/vm.qh`): the model spins (bonus items).
const MF_ROTATE: i32 = 8;

/// When a spawn function removes its item instead.
#[derive(Clone, Copy)]
enum Gate {
    /// Ammunition: off without `g_use_ammunition` or with its amount
    /// (this global) at 0 or below.
    Ammo(usize),
    /// Off with this global at 0 or below.
    Positive(usize),
    /// Off with this global false (0).
    On(usize),
}

/// Where a value set on the item comes from.
#[derive(Clone, Copy)]
enum Src {
    /// The item's `count` if set, else this global.
    CountOr(usize),
    /// This global.
    G(usize),
}

/// The bot's base rating of the item.
#[derive(Clone, Copy)]
enum Rating {
    G(usize),
    Const(f32),
}

/// One spawn function.
struct Spawn {
    gate: Gate,
    /// The smaller kind it falls back to (its spawn function, of
    /// [`CALLS`]) when this global is at or below that one: a medium
    /// armor worth no more than a small one spawns as a small one.
    /// `spawnfunc_item_health_medium` compares the large health with the
    /// small one (not its own amount): kept as the QuakeC has it.
    fallback: Option<(usize, usize, usize)>,
    /// The hint it adds (of [`STRINGS`]), before setting its values.
    hint: Option<usize>,
    /// Its values, in the QuakeC's order.
    set: [Option<(usize, Src)>; 2],
    /// `item_start`'s arguments: the model global, then of [`STRINGS`]
    /// the default model, the sound and the name; the respawn time and
    /// jitter globals; the item bits, flags, the pickup rating function
    /// (of [`CALLS`]) and the rating.
    model: usize,
    defmodel: usize,
    sound: usize,
    respawn: (usize, usize),
    name: usize,
    items: f32,
    flags: f32,
    eval: usize,
    rating: Rating,
    /// After: the model spins, glows by client (`item_glow_customize`),
    /// and its powerup's init function (of [`CALLS`]).
    rotate: bool,
    glow: bool,
    init: Option<usize>,
}

const AMMO_TIMES: (usize, usize) = (g("g_pickup_respawntime_ammo"), g("g_pickup_respawntimejitter_ammo"));
const POWERUP_TIMES: (usize, usize) = (g("g_pickup_respawntime_powerup"), g("g_pickup_respawntimejitter_powerup"));
const LOW: Rating = Rating::G(g("BOT_PICKUP_RATING_LOW"));
const MID: Rating = Rating::G(g("BOT_PICKUP_RATING_MID"));
const HIGH: Rating = Rating::G(g("BOT_PICKUP_RATING_HIGH"));

const fn ammo(amount: &str, field: usize, model: &str, defmodel: &str, name: &str, items: f32, rating: f32) -> Spawn {
    Spawn {
        gate: Gate::Ammo(g(amount)),
        fallback: None,
        hint: None,
        set: [Some((field, Src::CountOr(g(amount)))), None],
        model: g(model),
        defmodel: s(defmodel),
        sound: s("misc/itempickup.wav"),
        respawn: AMMO_TIMES,
        name: s(name),
        items,
        flags: 0.0,
        eval: F_COMMODITY,
        rating: Rating::Const(rating),
        rotate: false,
        glow: false,
        init: None,
    }
}

#[allow(clippy::too_many_arguments)]
const fn powerup(on: &str, finished: usize, time: &str, model: &str, defmodel: &str, sound: &str, name: &str, items: f32, rotate: bool, glow: bool, init: &str) -> Spawn {
    Spawn {
        gate: Gate::On(g(on)),
        fallback: None,
        hint: None,
        set: [Some((finished, Src::CountOr(g(time)))), None],
        model: g(model),
        defmodel: s(defmodel),
        sound: s(sound),
        respawn: POWERUP_TIMES,
        name: s(name),
        items,
        flags: FLAG_POWERUP,
        eval: F_GENERIC,
        rating: Rating::Const(100000.0),
        rotate,
        glow,
        init: Some(c(init)),
    }
}

const ROCKETS: Spawn = ammo("g_pickup_rockets", AMMO_ROCKETS, "sv_model_ammorockets", "models/items/a_rockets.md3", "rockets", ITEM_ROCKETS, 3000.0);
const BULLETS: Spawn = ammo("g_pickup_nails", AMMO_NAILS, "sv_model_ammobullets", "models/items/a_bullets.mdl", "bullets", ITEM_NAILS, 2000.0);
const CELLS: Spawn = ammo("g_pickup_cells", AMMO_CELLS, "sv_model_ammocells", "models/items/a_cells.md3", "cells", ITEM_CELLS, 2000.0);
const SHELLS: Spawn = ammo("g_pickup_shells", AMMO_SHELLS, "sv_model_ammoshells", "models/items/a_shells.md3", "shells", ITEM_SHELLS, 500.0);

const ARMOR_SMALL: Spawn = Spawn {
    gate: Gate::Positive(g("g_pickup_armorsmall")),
    fallback: None,
    hint: None,
    set: [Some((ARMORVALUE, Src::G(g("g_pickup_armorsmall")))), Some((MAX_ARMORVALUE, Src::G(g("g_pickup_armorsmall_max"))))],
    model: g("sv_model_armorsmall"),
    defmodel: s("models/items/g_a1.md3"),
    sound: s("misc/armor1.wav"),
    respawn: (g("g_pickup_respawntime_armorsmall"), g("g_pickup_respawntimejitter_armorsmall")),
    name: s("5 Armor"),
    items: ITEM_ARMOR,
    flags: 0.0,
    eval: F_COMMODITY,
    rating: LOW,
    rotate: false,
    glow: false,
    init: None,
};
const ARMOR_MEDIUM: Spawn = Spawn {
    gate: Gate::Positive(g("g_pickup_armormedium")),
    fallback: Some((g("g_pickup_armormedium"), g("g_pickup_armorsmall"), c("spawnfunc_item_armor_small"))),
    hint: Some(s("Collect armor to stay alive longer.")),
    set: [Some((ARMORVALUE, Src::G(g("g_pickup_armormedium")))), Some((MAX_ARMORVALUE, Src::G(g("g_pickup_armormedium_max"))))],
    model: g("sv_model_armormedium"),
    defmodel: s("models/items/g_armormedium.md3"),
    sound: s("misc/armor10.wav"),
    respawn: (g("g_pickup_respawntime_armormedium"), g("g_pickup_respawntimejitter_armormedium")),
    name: s("25 Armor"),
    items: ITEM_ARMOR,
    flags: 0.0,
    eval: F_COMMODITY,
    rating: MID,
    rotate: false,
    glow: false,
    init: None,
};
const ARMOR_BIG: Spawn = Spawn {
    gate: Gate::Positive(g("g_pickup_armorbig")),
    fallback: Some((g("g_pickup_armorbig"), g("g_pickup_armormedium"), c("spawnfunc_item_armor_medium"))),
    hint: Some(s("Collect armor to stay alive longer.")),
    set: [Some((ARMORVALUE, Src::G(g("g_pickup_armorbig")))), Some((MAX_ARMORVALUE, Src::G(g("g_pickup_armorbig_max"))))],
    model: g("sv_model_armorbig"),
    defmodel: s("models/items/g_a50.md3"),
    sound: s("misc/armor17_5.wav"),
    respawn: (g("g_pickup_respawntime_armorbig"), g("g_pickup_respawntimejitter_armorbig")),
    name: s("50 Armor"),
    items: ITEM_ARMOR,
    flags: 0.0,
    eval: F_COMMODITY,
    rating: Rating::Const(20000.0),
    rotate: false,
    glow: false,
    init: None,
};
const ARMOR_LARGE: Spawn = Spawn {
    gate: Gate::Positive(g("g_pickup_armorlarge")),
    fallback: Some((g("g_pickup_armorlarge"), g("g_pickup_armorbig"), c("spawnfunc_item_armor_big"))),
    hint: Some(s("Collect armor to stay alive longer.")),
    set: [Some((ARMORVALUE, Src::G(g("g_pickup_armorlarge")))), Some((MAX_ARMORVALUE, Src::G(g("g_pickup_armorlarge_max"))))],
    model: g("sv_model_armorlarge"),
    defmodel: s("models/items/g_a25.md3"),
    sound: s("misc/armor25.wav"),
    respawn: (g("g_pickup_respawntime_armorlarge"), g("g_pickup_respawntimejitter_armorlarge")),
    name: s("100 Armor"),
    items: ITEM_ARMOR,
    flags: 0.0,
    eval: F_COMMODITY,
    rating: HIGH,
    rotate: false,
    glow: false,
    init: None,
};
const HEALTH_SMALL: Spawn = Spawn {
    gate: Gate::Positive(g("g_pickup_healthsmall")),
    fallback: None,
    hint: None,
    set: [Some((HEALTH, Src::G(g("g_pickup_healthsmall")))), Some((MAX_HEALTH, Src::G(g("g_pickup_healthsmall_max"))))],
    model: g("sv_model_healthsmall"),
    defmodel: s("models/items/g_h1.md3"),
    sound: s("misc/minihealth.wav"),
    respawn: (g("g_pickup_respawntime_healthsmall"), g("g_pickup_respawntimejitter_healthsmall")),
    name: s("5 Health"),
    items: ITEM_HEALTH,
    flags: 0.0,
    eval: F_COMMODITY,
    rating: LOW,
    rotate: false,
    glow: false,
    init: None,
};
const HEALTH_MEDIUM: Spawn = Spawn {
    gate: Gate::Positive(g("g_pickup_healthmedium")),
    // The large health against the small one (see `Spawn::fallback`).
    fallback: Some((g("g_pickup_healthlarge"), g("g_pickup_healthsmall"), c("spawnfunc_item_health_small"))),
    hint: None,
    set: [Some((MAX_HEALTH, Src::G(g("g_pickup_healthmedium_max")))), Some((HEALTH, Src::G(g("g_pickup_healthmedium"))))],
    model: g("sv_model_healthmedium"),
    defmodel: s("models/items/g_h25.md3"),
    sound: s("misc/mediumhealth.wav"),
    respawn: (g("g_pickup_respawntime_healthmedium"), g("g_pickup_respawntimejitter_healthmedium")),
    name: s("25 Health"),
    items: ITEM_HEALTH,
    flags: 0.0,
    eval: F_COMMODITY,
    rating: MID,
    rotate: false,
    glow: false,
    init: None,
};
const HEALTH_LARGE: Spawn = Spawn {
    gate: Gate::Positive(g("g_pickup_healthlarge")),
    fallback: Some((g("g_pickup_healthlarge"), g("g_pickup_healthmedium"), c("spawnfunc_item_health_medium"))),
    hint: None,
    set: [Some((MAX_HEALTH, Src::G(g("g_pickup_healthlarge_max")))), Some((HEALTH, Src::G(g("g_pickup_healthlarge"))))],
    model: g("sv_model_healthlarge"),
    defmodel: s("models/items/g_h50.md3"),
    sound: s("misc/mediumhealth.wav"),
    respawn: (g("g_pickup_respawntime_healthlarge"), g("g_pickup_respawntimejitter_healthlarge")),
    name: s("50 Health"),
    items: ITEM_HEALTH,
    flags: 0.0,
    eval: F_COMMODITY,
    rating: MID,
    rotate: false,
    glow: false,
    init: None,
};
const HEALTH_MEGA: Spawn = Spawn {
    gate: Gate::Positive(g("g_pickup_healthmega")),
    fallback: Some((g("g_pickup_healthmega"), g("g_pickup_healthlarge"), c("spawnfunc_item_health_large"))),
    hint: Some(s("Collect extra health to stay alive longer.")),
    set: [Some((MAX_HEALTH, Src::G(g("g_pickup_healthmega_max")))), Some((HEALTH, Src::G(g("g_pickup_healthmega"))))],
    model: g("sv_model_healthmega"),
    defmodel: s("models/items/g_h100.md3"),
    sound: s("misc/megahealth.wav"),
    respawn: (g("g_pickup_respawntime_healthmega"), g("g_pickup_respawntimejitter_healthmega")),
    name: s("100 Health"),
    items: ITEM_HEALTH,
    flags: 0.0,
    eval: F_COMMODITY,
    rating: HIGH,
    rotate: false,
    glow: false,
    init: None,
};
const STRENGTH: Spawn = powerup("g_powerup_strength", STRENGTH_FINISHED, "g_balance_powerup_strength_time", "sv_model_powerupstrength", "models/items/g_strength.md3", "misc/powerup.wav", "Strength Powerup", ITEM_STRENGTH, false, false, "powerup_strength_init");
// The akimbo uses the strength's model cvar, as the QuakeC does.
const AKIMBO: Spawn = powerup("g_powerup_akimbo", AKIMBO_FINISHED, "g_balance_powerup_akimbo_time", "sv_model_powerupstrength", "models/items/g_akimbo.md3", "misc/powerup.wav", "Akimbo Powerup", ITEM_AKIMBO, true, false, "powerup_akimbo_init");
const INVINCIBLE: Spawn = powerup("g_powerup_shield", INVINCIBLE_FINISHED, "g_balance_powerup_invincible_time", "sv_model_powerupinvincible", "models/items/g_invincible.md3", "misc/powerup_shield.wav", "Shield", ITEM_INVINCIBLE, false, false, "powerup_invincible_init");
const INVISIBILITY: Spawn = powerup("g_powerup_invisibility", INVISIBILITY_FINISHED, "g_balance_powerup_invisibility_time", "sv_model_powerupinvisibility", "models/items/g_invisibility.md3", "misc/powerup.wav", "Invisibility", ITEM_INVISIBILITY, true, true, "powerup_invisibility_init");
const SPEED: Spawn = powerup("g_powerup_speed", SPEED_FINISHED, "g_balance_powerup_speed_time", "sv_model_powerupspeed", "models/items/g_speed.md3", "misc/powerup_shield.wav", "Speed", ITEM_SPEED, true, true, "powerup_speed_init");

/// `void(void)`: spawn function `spec` with `self` the item.
fn item_spawn(env: &mut RuleEnv, spec: &Spawn) -> anyhow::Result<Option<[u32; 3]>> {
    let me = env.global(g("self"));
    let off = match spec.gate {
        Gate::Ammo(amount) => !env.global_true(g("g_use_ammunition")) || env.global_float(amount) <= 0.0,
        Gate::Positive(amount) => env.global_float(amount) <= 0.0,
        Gate::On(on) => !env.global_true(on),
    };
    if off {
        env.call(F_REMOVE, &[ent(me)])?;
        return Ok(Some([env.vm.globals[0]; 3]));
    }
    if let Some((this, other, smaller)) = spec.fallback
        && env.global_float(this) <= env.global_float(other)
    {
        env.call(smaller, &[])?;
        return Ok(Some([env.vm.globals[0]; 3]));
    }
    if let Some(hint) = spec.hint {
        let text = env.string(hint);
        env.call(F_HINT_ADD, &[text])?;
    }
    for &(field, src) in spec.set.iter().flatten() {
        let v = match src {
            Src::CountOr(k) => {
                let count = env.field_float(me, COUNT)?;
                if count != 0.0 { count } else { env.global_float(k) }
            }
            Src::G(k) => env.global_float(k),
        };
        env.set_field_float(me, field, v)?;
    }
    let rating = match spec.rating {
        Rating::G(k) => env.global_float(k),
        Rating::Const(x) => x,
    };
    let eval = env.function(spec.eval);
    let args = [
        [env.global(spec.model), 0, 0],
        env.string(spec.defmodel),
        env.string(spec.sound),
        arg(env.global_float(spec.respawn.0)),
        arg(env.global_float(spec.respawn.1)),
        env.string(spec.name),
        arg(spec.items),
        arg(spec.flags),
        [eval, 0, 0],
        arg(rating),
    ];
    env.call(F_ITEM_START, &args)?;
    // `self` again: `item_start` keeps it, but its fields are written on
    // the entity even once removed, as the QuakeC's.
    if spec.rotate {
        let flags = env.field_float(me, MODELFLAGS)? as i32 | MF_ROTATE;
        env.set_field_float(me, MODELFLAGS, flags as f32)?;
    }
    if spec.glow {
        let glow = env.function(F_GLOW);
        env.set_field(me, CUSTOMIZE, glow)?;
    }
    if let Some(init) = spec.init {
        env.call(init, &[])?;
    }
    Ok(Some([env.vm.globals[0]; 3]))
}

macro_rules! spawn_rules {
    ($($rule:ident, $fn:ident, $spec:ident, $name:literal, $code:literal;)*) => {
        $(
            fn $fn(env: &mut RuleEnv, _: &[[u32; 3]]) -> anyhow::Result<Option<[u32; 3]>> {
                item_spawn(env, &$spec)
            }
            #[doc = concat!("`", $name, "` (`server/item.qc`), from the table.")]
            pub(super) const $rule: Rule = Rule {
                function: $name,
                cvar: "sv_rust_item_spawn",
                code: $code,
                parms: &[],
                returns: 0,
                fields: FIELDS,
                globals: GLOBALS,
                calls: CALLS,
                strings: STRINGS,
                run: RuleRun::Acts($fn),
            };
        )*
    };
}

spawn_rules! {
    ITEM_ROCKETS_SPAWN, rockets, ROCKETS, "spawnfunc_item_rockets", 0x8c3e0da6fcb0a013;
    ITEM_BULLETS_SPAWN, bullets, BULLETS, "spawnfunc_item_bullets", 0xaf7d1d996bdfdcbe;
    ITEM_CELLS_SPAWN, cells, CELLS, "spawnfunc_item_cells", 0xfd04a42a3c810eec;
    ITEM_SHELLS_SPAWN, shells, SHELLS, "spawnfunc_item_shells", 0x39c3ee102c5522ab;
    ITEM_ARMOR_SMALL_SPAWN, armor_small, ARMOR_SMALL, "spawnfunc_item_armor_small", 0x9f59895a274eeac4;
    ITEM_ARMOR_MEDIUM_SPAWN, armor_medium, ARMOR_MEDIUM, "spawnfunc_item_armor_medium", 0x15c719968249bdf2;
    ITEM_ARMOR_BIG_SPAWN, armor_big, ARMOR_BIG, "spawnfunc_item_armor_big", 0xfcd0eb068341a5d3;
    ITEM_ARMOR_LARGE_SPAWN, armor_large, ARMOR_LARGE, "spawnfunc_item_armor_large", 0x48b1e6edd1bb0ac1;
    ITEM_HEALTH_SMALL_SPAWN, health_small, HEALTH_SMALL, "spawnfunc_item_health_small", 0x7c3e1d5909a2b524;
    ITEM_HEALTH_MEDIUM_SPAWN, health_medium, HEALTH_MEDIUM, "spawnfunc_item_health_medium", 0xcab8d0bc72763435;
    ITEM_HEALTH_LARGE_SPAWN, health_large, HEALTH_LARGE, "spawnfunc_item_health_large", 0xe505211ccdb00ea7;
    ITEM_HEALTH_MEGA_SPAWN, health_mega, HEALTH_MEGA, "spawnfunc_item_health_mega", 0xd9bfadf714c7c9cd;
    ITEM_STRENGTH_SPAWN, strength, STRENGTH, "spawnfunc_item_strength", 0x1179f944a83c08cd;
    ITEM_AKIMBO_SPAWN, akimbo, AKIMBO, "spawnfunc_item_akimbo", 0xc8eba6a31fc286d4;
    ITEM_INVINCIBLE_SPAWN, invincible, INVINCIBLE, "spawnfunc_item_invincible", 0xff79747efb4f295b;
    ITEM_INVISIBILITY_SPAWN, invisibility, INVISIBILITY, "spawnfunc_item_invisibility", 0xd70cc1615fb1545c;
    ITEM_SPEED_SPAWN, speed, SPEED, "spawnfunc_item_speed", 0x518cc9b712608d94;
}
