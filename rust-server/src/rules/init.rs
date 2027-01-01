//! The game's settings read at the start of a map: the `*_init`
//! functions that copy cvars into globals (`CVAR_CACHE`,
//! `server/cvar.qh`) and set what follows from them. Each runs once per
//! map, before the first frame; every lockstep game compares the globals
//! they leave.

use super::arg;
use crate::vm::{Rule, RuleEnv, RuleRun, Vm};
use rexuiz_game::quakec::{bitor, max};

/// How a step copies its cvar into its global, as the QuakeC macros do.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Cache {
    /// `CVAR_CACHE(x)`: `x = cvar("x")`.
    F,
    /// `CVAR_CACHE_STR(x)`: `str_unzone_ifneeded(x); x =
    /// cvar_string_zone_ifneeded("x")`.
    S,
    /// `x = cvar_string_zone_ifneeded("x")` and, not empty,
    /// `precache_sound(x)` (the old value not unzoned).
    Z,
    /// `PHYSICS_CVAR_CACHE(x)`: `x = physics_cvar("x")`, the `g_` cvar
    /// preferred (`server/physics.qc`).
    P,
    /// A vector: `x = stov(cvar_string("x"))` (`CVAR_CACHE_VEC`).
    V,
}

/// A rule's lists for [`run_steps`]: its globals (the extra ones first,
/// then each step's global) and its strings (the extra ones first, then
/// each step's cvar name), and the steps' kinds, in the QuakeC's order.
/// A step `KIND name` reads cvar `name`; `KIND name = "cvar"` another.
macro_rules! cvar_steps {
    (globals: [$($g:literal),* $(,)?], strings: [$($s:literal),* $(,)?], steps: [$($kind:ident $name:ident $(= $cvar:literal)?),* $(,)?]) => {
        (
            &[$($g,)* $(stringify!($name),)*],
            &[$($s,)* $(cvar_steps!(@cvar $name $($cvar)?),)*],
            &[$(Cache::$kind,)*],
        )
    };
    (@cvar $name:ident) => { stringify!($name) };
    (@cvar $name:ident $cvar:literal) => { $cvar };
}

/// The rule's functions [`run_steps`] calls, by their place in its
/// [`Rule::calls`]; `None` for a kind the rule has no step of.
pub(super) struct StepCalls {
    pub cvar: usize,
    pub unzone: Option<usize>,
    pub zone: Option<usize>,
    pub precache_sound: Option<usize>,
    pub physics_cvar: Option<usize>,
    /// `cvar_string` and `stov`, for [`Cache::V`].
    pub cvar_string: Option<usize>,
    pub stov: Option<usize>,
}

/// Runs steps `range` of `kinds`: step `i`'s global is the rule's global
/// `g0 + i`, its cvar name the rule's string `s0 + i`. The builtins and
/// functions are called as the QuakeC calls them, in its order, so zoned
/// strings and the physics cvars' copies (`vm_cvar_set`) are the same.
pub(super) fn run_steps(env: &mut RuleEnv, kinds: &[Cache], range: std::ops::Range<usize>, g0: usize, s0: usize, calls: &StepCalls) -> anyhow::Result<()> {
    let missing = || anyhow::anyhow!("a cvar step without its function");
    for i in range {
        let (global, name) = (g0 + i, env.string(s0 + i));
        let value = match kinds[i] {
            Cache::F => env.call(calls.cvar, &[name])?[0],
            Cache::S => {
                let old = env.global(global);
                env.call(calls.unzone.ok_or_else(missing)?, &[[old, 0, 0]])?;
                env.call(calls.zone.ok_or_else(missing)?, &[name])?[0]
            }
            Cache::Z => {
                let s = env.call(calls.zone.ok_or_else(missing)?, &[name])?[0];
                env.set_global(global, s);
                // `precache_sound` gets the global's value, set first.
                if !env.vm.string(s as i32).is_empty() {
                    env.call(calls.precache_sound.ok_or_else(missing)?, &[[s, 0, 0]])?;
                }
                s
            }
            Cache::P => env.call(calls.physics_cvar.ok_or_else(missing)?, &[name])?[0],
            Cache::V => {
                let text = env.call(calls.cvar_string.ok_or_else(missing)?, &[name])?;
                let v = env.call(calls.stov.ok_or_else(missing)?, &[text])?;
                env.set_global_vec(global, v.map(f32::from_bits));
                continue;
            }
        };
        env.set_global(global, value);
    }
    Ok(())
}

/// The lists of `item_init`.
const ITEM_INIT_LISTS: (&[&str], &[&str], &[Cache]) = cvar_steps!(
    globals: [
        "player_start_weapons",
        "player_start_items",
        "player_start_health",
        "player_start_armorvalue",
        "player_start_ammo_shells",
        "player_start_ammo_nails",
        "player_start_ammo_rockets",
        "player_start_ammo_cells",
        "weapon_info_chain",
        "player_start_weapons_extra",
    ],
    strings: [
        "g_balance_health_start",
        "g_balance_armor_start",
        "g_start_ammo_shells",
        "g_start_ammo_nails",
        "g_start_ammo_rockets",
        "g_start_ammo_cells",
        "g_start_weapon_",
    ],
    steps: [
        F g_balance_pause_armor_rot, F g_balance_pause_fuel_rot, F g_balance_pause_health_regen, F g_balance_pause_health_rot,
        F g_fullbrightitems,
        F g_pickup_respawntime_weapon, F g_pickup_respawntime_ammo,
        F g_pickup_respawntime_healthsmall, F g_pickup_respawntime_healthmedium, F g_pickup_respawntime_healthlarge, F g_pickup_respawntime_healthmega,
        F g_pickup_respawntime_armorsmall, F g_pickup_respawntime_armormedium, F g_pickup_respawntime_armorbig, F g_pickup_respawntime_armorlarge,
        F g_pickup_respawntime_powerup,
        F g_pickup_respawntimejitter_weapon, F g_pickup_respawntimejitter_ammo,
        F g_pickup_respawntimejitter_healthsmall, F g_pickup_respawntimejitter_healthmedium, F g_pickup_respawntimejitter_healthlarge, F g_pickup_respawntimejitter_healthmega,
        F g_pickup_respawntimejitter_armorsmall, F g_pickup_respawntimejitter_armormedium, F g_pickup_respawntimejitter_armorbig, F g_pickup_respawntimejitter_armorlarge,
        F g_pickup_respawntimejitter_powerup,
        F g_pickup_respawntime_mushroom, F g_pickup_respawntimejitter_mushroom,
        F g_pickup_shells_max, F g_pickup_nails_max, F g_pickup_rockets_max, F g_pickup_cells_max, F g_pickup_fuel_max,
        F g_use_ammunition, F g_pickup_items, F g_pickup_nodrop, F g_pickup_weapons, F g_pickup_weapons_max,
        F g_pickup_shells, F g_pickup_nails, F g_pickup_rockets, F g_pickup_cells, F g_pickup_fuel,
        F g_pickup_armorsmall, F g_pickup_armorsmall_max, F g_pickup_armormedium, F g_pickup_armormedium_max,
        F g_pickup_armorbig, F g_pickup_armorbig_max, F g_pickup_armorlarge, F g_pickup_armorlarge_max,
        F g_pickup_healthsmall, F g_pickup_healthsmall_max, F g_pickup_healthmedium, F g_pickup_healthmedium_max,
        F g_pickup_healthlarge, F g_pickup_healthlarge_max, F g_pickup_healthmega, F g_pickup_healthmega_max,
        F g_pickup_fuel_jetpack, F g_pickup_use_wait,
        F g_powerup_akimbo, F g_powerup_strength, F g_powerup_speed, F g_powerup_invisibility, F g_powerup_shield, F g_powerup_addition,
        F g_balance_powerup_akimbo_time, F g_balance_powerup_strength_time, F g_balance_powerup_invisibility_time,
        F g_balance_powerup_invincible_time, F g_balance_powerup_speed_time,
        F g_pickup_weapon_ammo_limit, F g_pickup_dropped_lifetime, F g_pickup_ammo_negative_is_infinite,
        F sv_gameplayfix_item_ignore_nodrop, F sv_gameplayfix_item_ignore_noimpact, F sv_item_tracecull,
        S sv_model_powerupstrength, S sv_model_powerupinvincible, S sv_model_powerupinvisibility, S sv_model_powerupspeed,
        S sv_model_ammobullets, S sv_model_ammocells, S sv_model_ammorockets, S sv_model_ammoshells,
        S sv_model_healthsmall, S sv_model_healthmedium, S sv_model_healthlarge, S sv_model_healthmega,
        S sv_model_mushroom,
        Z sv_sound_mushroom,
        S sv_model_armorsmall, S sv_model_armormedium, S sv_model_armorbig, S sv_model_armorlarge,
        F g_weapon_stay, F g_ghost_items,
    ]
);

/// `item_init` (`server/item.qc`): the items' settings (respawn times
/// and their jitter, pickup amounts and limits, powerups, models) copied
/// from their cvars, the ghost items' alpha (`g_ghost_items` 1 or more
/// becomes 0.13), and what players start with: health, armour,
/// ammunition (none and `ITEM_UNLIMITED_AMMO` without
/// `g_use_ammunition`, negative counts as 0) and the weapons whose
/// `g_start_weapon_NAME` is above 0, precached.
/// Switched by `sv_rust_item_init`.
pub(super) const ITEM_INIT: Rule = Rule {
    function: "item_init",
    cvar: "sv_rust_item_init",
    code: 0x59cca085dd735ec2,
    parms: &[],
    returns: 0,
    fields: &["enemy", "weapon", "netname", "weapons", "weapons_extra"],
    globals: ITEM_INIT_LISTS.0,
    calls: &["cvar", "str_unzone_ifneeded", "cvar_string_zone_ifneeded", "precache_sound", "vm_strcat", "weapon_precache"],
    strings: ITEM_INIT_LISTS.1,
    run: RuleRun::Acts(item_init),
};

/// `void(void)`.
fn item_init(env: &mut RuleEnv, _: &[[u32; 3]]) -> anyhow::Result<Option<[u32; 3]>> {
    const ENEMY: usize = 0;
    const WEAPON: usize = 1;
    const NETNAME: usize = 2;
    const WEAPONS: usize = 3;
    const WEAPONS_EXTRA: usize = 4;
    const G_START_WEAPONS: usize = 0;
    const G_START_ITEMS: usize = 1;
    const G_START_HEALTH: usize = 2;
    const G_START_ARMOR: usize = 3;
    /// Shells, nails, rockets, cells.
    const G_START_AMMO: usize = 4;
    const G_CHAIN: usize = 8;
    const G_START_WEAPONS_EXTRA: usize = 9;
    const S_HEALTH_START: usize = 0;
    const S_ARMOR_START: usize = 1;
    /// Shells, nails, rockets, cells.
    const S_AMMO_START: usize = 2;
    const S_START_WEAPON: usize = 6;
    const F_CVAR: usize = 0;
    const F_UNZONE: usize = 1;
    const F_ZONE: usize = 2;
    const F_PRECACHE_SOUND: usize = 3;
    const F_STRCAT: usize = 4;
    const F_WEAPON_PRECACHE: usize = 5;
    /// `ITEM_UNLIMITED_AMMO` (`client-server/item.qh`).
    const ITEM_UNLIMITED_AMMO: i32 = 3;
    /// The ghost items' alpha for `g_ghost_items` 1 or more.
    const GHOST_ALPHA: f32 = 0.13;
    let kinds = ITEM_INIT_LISTS.2;
    let (g0, s0) = (ITEM_INIT_LISTS.0.len() - kinds.len(), ITEM_INIT_LISTS.1.len() - kinds.len());
    let calls = StepCalls { cvar: F_CVAR, unzone: Some(F_UNZONE), zone: Some(F_ZONE), precache_sound: Some(F_PRECACHE_SOUND), physics_cvar: None, cvar_string: None, stov: None };
    run_steps(env, kinds, 0..kinds.len(), g0, s0, &calls)?;
    // The last two steps: `g_weapon_stay`, `g_ghost_items`.
    let ghost = g0 + kinds.len() - 1;
    if env.global_float(ghost) >= 1.0 {
        env.set_global_float(ghost, GHOST_ALPHA);
    }
    let cvar = |env: &mut RuleEnv, s: usize| -> anyhow::Result<f32> {
        let name = env.string(s);
        Ok(f32::from_bits(env.call(F_CVAR, &[name])?[0]))
    };
    env.set_global_float(G_START_WEAPONS, 0.0);
    env.set_global_float(G_START_ITEMS, 0.0);
    let health = cvar(env, S_HEALTH_START)?;
    env.set_global_float(G_START_HEALTH, health);
    let armor = cvar(env, S_ARMOR_START)?;
    env.set_global_float(G_START_ARMOR, armor);
    // `g_use_ammunition`, step 34.
    let use_ammunition = g0 + ITEM_INIT_LISTS.0[g0..].iter().position(|&n| n == "g_use_ammunition").expect("a step");
    if Vm::truth(env.global(use_ammunition)) {
        for k in 0..4 {
            let v = cvar(env, S_AMMO_START + k)?;
            env.set_global_float(G_START_AMMO + k, max(&[0.0, v]));
        }
    } else {
        for k in 0..4 {
            env.set_global_float(G_START_AMMO + k, 0.0);
        }
        let items = bitor(env.global_float(G_START_ITEMS), ITEM_UNLIMITED_AMMO);
        env.set_global_float(G_START_ITEMS, items);
    }
    let mut e = env.global(G_CHAIN);
    while Vm::truth(e) {
        if env.field_true(e, WEAPON)? {
            let (prefix, netname) = (env.string(S_START_WEAPON), env.field(e, NETNAME)?);
            let name = env.call(F_STRCAT, &[prefix, [netname, 0, 0]])?;
            if f32::from_bits(env.call(F_CVAR, &[name])?[0]) > 0.0 {
                let weapons = bitor(env.global_float(G_START_WEAPONS), env.field_float(e, WEAPONS)? as i32);
                env.set_global_float(G_START_WEAPONS, weapons);
                let extra = bitor(env.global_float(G_START_WEAPONS_EXTRA), env.field_float(e, WEAPONS_EXTRA)? as i32);
                env.set_global_float(G_START_WEAPONS_EXTRA, extra);
                let weapon = env.field(e, WEAPON)?;
                env.call(F_WEAPON_PRECACHE, &[[weapon, 0, 0]])?;
            }
        }
        e = env.field(e, ENEMY)?;
    }
    // `DONE` returns slot 0, as a `void` function's end does.
    Ok(Some([env.vm.globals[0]; 3]))
}

/// The lists of `physics_init`.
const PHYSICS_INIT_LISTS: (&[&str], &[&str], &[Cache]) = cvar_steps!(
    globals: [
        "physics_sideview_player_alpha_mod_next",
        "plugin_chain_player_alpha_mod",
        "physics_player_damage_handle_next",
        "plugin_chain_player_damage_handle",
        "g_topview",
        "g_topview_angles",
        "physics_have_doubjejump",
        "physics_initiated",
        "client_max_count",
        "physics_client_connect_real_next",
        "plugin_chain_client_connect_real",
        "physics_client_disconnect_real_next",
        "plugin_chain_client_disconnect_real",
    ],
    strings: [
        "sys_ticrate",
        "0.008",
        "0.032",
        "Doubletapping any direction key can be used as trick dodging.",
        "You can move faster with double tapping forward button then holding jump button.",
        "g_topview",
        "collision_triangle_directional",
        "-1",
        "physics",
    ],
    steps: [
        P sv_stepheight, P sv_gravity, P sv_maxairspeed, P sv_maxspeed, P sv_friction, P sv_accelerate, P sv_airaccelerate,
        P sv_airaccel_sideways_friction, P sv_airaccel_qw, P sv_stopspeed, P sv_airstopaccelerate, P sv_airstrafeaccelerate,
        P sv_maxairstrafespeed, P sv_aircontrol, P sv_warsowbunny_airforwardaccel, P sv_warsowbunny_accel,
        P sv_warsowbunny_topspeed, P sv_warsowbunny_turnaccel, P sv_warsowbunny_backtosideratio, P sv_jumpvelocity,
        F g_velocity_rounding, F g_jumpvelocity_nodecrease, F g_jumpvelocity_noincrease,
        F sv_waterjumpvelocity = "g_waterjumpvelocity",
        P sv_gameplayfix_q2airaccelerate,
        F g_stepairslowdown, F g_q2doublejump, F g_slicksurfaces_allowjump, F g_slicksurfaces_levitation,
        F sv_pogostick = "g_pogostick", F sv_disable_crouch = "g_disable_crouch",
        F g_walljump, F g_walljump_delay, F g_walljump_delay_other_plane, F g_walljump_force,
        F g_walljump_velocity_xy_factor, F g_walljump_velocity_z_factor, F g_walljump_velocity_reflection, F g_walljump_other_plane_cos,
        F g_dodging, F g_physics_fixed,
        // `sys_ticrate` set.
        F g_adjust_view_offset, P g_waterfriction = "sv_waterfriction", F g_waterfriction_use_waterlevel,
        P g_wateraccelerate = "sv_wateraccelerate", F g_maxwaterspeed,
        // The dodging hints.
        F g_dodging_delay, F g_dodging_frozen, F g_dodging_frozen_delay, F g_dodging_frozen_factor, F g_dodging_horiz_speed, F g_dodging_up_speed,
        F sv_spectator_speed_multiplier, F g_jump_grunt, F g_dodging_sound, F g_walljump_smokeparticle_num,
        F g_steponskydamage, F g_steponslope, F g_nodropdamage, F g_jump_nofalldamage,
        F g_punchangle_decrease_speed, F g_punchangle_decrease_delay, F g_skimming_time,
        F g_cpmdoublejump, F g_doublejump_nopogostick, F g_climb, F g_climb_height,
        // `physics_climb_init`.
        F g_climb_speed, F g_doublejump, F g_doublejump_speed, F g_overbounce, F g_walk_align_to_ground,
        // Only while off: once on, the side view stays for the map.
        F g_sideview,
        F g_sideview_up,
        // The same.
        F g_nofriction_cpm_hacks,
        S sv_overbounce_sound,
    ]
);

/// `physics_init` (`server/physics.qc`): the movement's settings copied
/// from their cvars (a `g_` cvar preferred to its `sv_` one, which then
/// takes its value: `physics_cvar`), `sys_ticrate` 0.008 with
/// `g_physics_fixed` (else 0.032), the dodging hints, the climbing set
/// up, the side view's and CPM hacks' plugins hooked the first time they
/// are on, the overbounce sound precached, the top view's angles
/// (`g_topview`), `collision_triangle_directional` -1 when unset, and,
/// the first time, its connect and disconnect hooks and its ability; on
/// later calls, each real client's physics entity sent again.
/// Switched by `sv_rust_physics_init`.
pub(super) const PHYSICS_INIT: Rule = Rule {
    function: "physics_init",
    cvar: "sv_rust_physics_init",
    code: 0xb2d8213d33032064,
    parms: &[],
    returns: 0,
    fields: &["flags", "player_physic", "SendFlags"],
    globals: PHYSICS_INIT_LISTS.0,
    calls: &[
        "cvar",
        "str_unzone_ifneeded",
        "cvar_string_zone_ifneeded",
        "precache_sound",
        "physics_cvar",
        "cvar_set",
        "hint_add",
        "physics_climb_init",
        "physics_sideview_player_alpha_mod",
        "physics_player_damage_handle",
        "cvar_string",
        "vm_stov",
        "registercvar",
        "nextent",
        "vm_num_for_edict",
        "clienttype",
        "physics_client_connect_real",
        "physics_client_disconnect_real",
        "ability_register",
        "physics_ability_init",
    ],
    strings: PHYSICS_INIT_LISTS.1,
    run: RuleRun::Acts(physics_init),
};

/// `void(void)`.
fn physics_init(env: &mut RuleEnv, _: &[[u32; 3]]) -> anyhow::Result<Option<[u32; 3]>> {
    const FLAGS: usize = 0;
    const PLAYER_PHYSIC: usize = 1;
    const SENDFLAGS: usize = 2;
    const G_SIDEVIEW_NEXT: usize = 0;
    const G_CHAIN_ALPHA: usize = 1;
    const G_CPM_NEXT: usize = 2;
    const G_CHAIN_DAMAGE: usize = 3;
    const G_TOPVIEW: usize = 4;
    const G_TOPVIEW_ANGLES: usize = 5;
    const G_HAVE_DOUBLEJUMP: usize = 6;
    const G_INITIATED: usize = 7;
    const G_CLIENT_MAX: usize = 8;
    const G_CONNECT_NEXT: usize = 9;
    const G_CHAIN_CONNECT: usize = 10;
    const G_DISCONNECT_NEXT: usize = 11;
    const G_CHAIN_DISCONNECT: usize = 12;
    const S_TICRATE: usize = 0;
    const S_FIXED: usize = 1;
    const S_FREE: usize = 2;
    const S_HINT_DODGING: usize = 3;
    const S_HINT_FASTER: usize = 4;
    const S_TOPVIEW: usize = 5;
    const S_TRIANGLE: usize = 6;
    const S_MINUS_ONE: usize = 7;
    const S_PHYSICS: usize = 8;
    const F_CVAR: usize = 0;
    const F_UNZONE: usize = 1;
    const F_ZONE: usize = 2;
    const F_PRECACHE_SOUND: usize = 3;
    const F_PHYSICS_CVAR: usize = 4;
    const F_CVAR_SET: usize = 5;
    const F_HINT_ADD: usize = 6;
    const F_CLIMB_INIT: usize = 7;
    const F_SIDEVIEW_ALPHA: usize = 8;
    const F_CPM_DAMAGE: usize = 9;
    const F_CVAR_STRING: usize = 10;
    const F_STOV: usize = 11;
    const F_REGISTERCVAR: usize = 12;
    const F_NEXTENT: usize = 13;
    const F_NUM_FOR_EDICT: usize = 14;
    const F_CLIENTTYPE: usize = 15;
    const F_CONNECT: usize = 16;
    const F_DISCONNECT: usize = 17;
    const F_ABILITY_REGISTER: usize = 18;
    const F_ABILITY_INIT: usize = 19;
    let (globals, _, kinds) = PHYSICS_INIT_LISTS;
    let (g0, s0) = (globals.len() - kinds.len(), PHYSICS_INIT_LISTS.1.len() - kinds.len());
    // A step's number, by its global's name.
    let step = |name: &str| globals[g0..].iter().position(|&n| n == name).expect("a step");
    let value = |env: &RuleEnv, name: &str| env.global(g0 + step(name));
    let calls = StepCalls { cvar: F_CVAR, unzone: Some(F_UNZONE), zone: Some(F_ZONE), precache_sound: Some(F_PRECACHE_SOUND), physics_cvar: Some(F_PHYSICS_CVAR), cvar_string: None, stov: None };
    let steps = |env: &mut RuleEnv, from: &str, to: &str| run_steps(env, kinds, step(from)..step(to) + 1, g0, s0, &calls);
    steps(env, "sv_stepheight", "g_physics_fixed")?;
    let rate = if Vm::truth(value(env, "g_physics_fixed")) { S_FIXED } else { S_FREE };
    let (name, rate) = (env.string(S_TICRATE), env.string(rate));
    env.call(F_CVAR_SET, &[name, rate])?;
    steps(env, "g_adjust_view_offset", "g_maxwaterspeed")?;
    if Vm::truth(value(env, "g_dodging")) {
        for hint in [S_HINT_DODGING, S_HINT_FASTER] {
            let text = env.string(hint);
            env.call(F_HINT_ADD, &[text])?;
        }
    }
    steps(env, "g_dodging_delay", "g_climb_height")?;
    if Vm::truth(value(env, "g_climb")) {
        env.call(F_CLIMB_INIT, &[])?;
    }
    steps(env, "g_climb_speed", "g_walk_align_to_ground")?;
    // A plugin hooked once, when its setting first turns on.
    let hook_once = |env: &mut RuleEnv, setting: &str, (next, chain, own): (usize, usize, usize), steps: &mut dyn FnMut(&mut RuleEnv) -> anyhow::Result<()>| -> anyhow::Result<()> {
        if !Vm::truth(value(env, setting)) {
            steps(env)?;
            if Vm::truth(value(env, setting)) {
                env.set_global(next, env.global(chain));
                let f = env.function(own);
                env.set_global(chain, f);
            }
        }
        Ok(())
    };
    hook_once(env, "g_sideview", (G_SIDEVIEW_NEXT, G_CHAIN_ALPHA, F_SIDEVIEW_ALPHA), &mut |env| steps(env, "g_sideview", "g_sideview"))?;
    steps(env, "g_sideview_up", "g_sideview_up")?;
    hook_once(env, "g_nofriction_cpm_hacks", (G_CPM_NEXT, G_CHAIN_DAMAGE, F_CPM_DAMAGE), &mut |env| steps(env, "g_nofriction_cpm_hacks", "g_nofriction_cpm_hacks"))?;
    steps(env, "sv_overbounce_sound", "sv_overbounce_sound")?;
    let sound = value(env, "sv_overbounce_sound");
    if !env.vm.string(sound as i32).is_empty() {
        env.call(F_PRECACHE_SOUND, &[[sound, 0, 0]])?;
    }
    let name = env.string(S_TOPVIEW);
    let s = env.call(F_CVAR_STRING, &[name])?;
    if !env.vm.string(s[0] as i32).is_empty() {
        env.set_global_float(G_TOPVIEW, 1.0);
        let angles = env.call(F_STOV, &[s])?;
        env.set_global_vec(G_TOPVIEW_ANGLES, angles.map(f32::from_bits));
    }
    let name = env.string(S_TRIANGLE);
    let s = env.call(F_CVAR_STRING, &[name])?;
    if env.vm.string(s[0] as i32).is_empty() {
        let minus_one = env.string(S_MINUS_ONE);
        env.call(F_REGISTERCVAR, &[name, minus_one])?;
        env.call(F_CVAR_SET, &[name, minus_one])?;
    }
    // `g_q2doublejump || g_cpmdoublejump`: 1 or 0.
    let double = Vm::truth(value(env, "g_q2doublejump")) || Vm::truth(value(env, "g_cpmdoublejump"));
    env.set_global_float(G_HAVE_DOUBLEJUMP, if double { 1.0 } else { 0.0 });
    if Vm::truth(env.global(G_INITIATED)) {
        // `CLIENT_FOR_EACH_REAL(e) e.player_physic.SendFlags |= 3`.
        let mut e = 0;
        loop {
            e = super::common::next_real_client(env, e, FLAGS, (F_NEXTENT, F_NUM_FOR_EDICT, F_CLIENTTYPE), G_CLIENT_MAX)?;
            if e == 0 {
                break;
            }
            let physic = env.field(e, PLAYER_PHYSIC)?;
            let sendflags = bitor(env.field_float(physic, SENDFLAGS)?, 3);
            env.set_field_float(physic, SENDFLAGS, sendflags)?;
        }
    } else {
        env.set_global(G_CONNECT_NEXT, env.global(G_CHAIN_CONNECT));
        let f = env.function(F_CONNECT);
        env.set_global(G_CHAIN_CONNECT, f);
        env.set_global(G_DISCONNECT_NEXT, env.global(G_CHAIN_DISCONNECT));
        let f = env.function(F_DISCONNECT);
        env.set_global(G_CHAIN_DISCONNECT, f);
        let (name, init) = (env.string(S_PHYSICS), env.function(F_ABILITY_INIT));
        env.call(F_ABILITY_REGISTER, &[name, [init, 0, 0]])?;
        env.set_global_float(G_INITIATED, 1.0);
    }
    Ok(Some([env.vm.globals[0]; 3]))
}

/// The lists of `player_init`. `g_reset_on_join` is cached twice, as
/// the QuakeC does.
const PLAYER_INIT_LISTS: (&[&str], &[&str], &[Cache]) = cvar_steps!(
    globals: [
        "player_init_done",
        "PL_VIEW_OFS",
        "PL_MIN",
        "PL_MAX",
        "PL_CROUCH_VIEW_OFS",
        "PL_CROUCH_MIN",
        "PL_CROUCH_MAX",
    ],
    strings: [
        "g_player_view_ofs",
        "g_player_maxsxy",
        "g_player_maxsz",
        "g_player_crouch_view_ofs",
        "g_player_crouch_maxsz",
        "Extra announcer sound pushfrag ",
        "Extra announcer sound doublekill ",
        "Extra announcer sound firstblood ",
        "\n",
    ],
    steps: [
        F g_respawn_delay, F g_respawn_mapsettings, F g_respawn_mapsettings_delay, F g_respawn_mapsettings_waves,
        F g_respawn_waves, F g_fullbrightplayers,
        // Only the first time.
        S g_player_debris,
        F g_player_death_sound,
        F g_balance_armor_blockpercent, F g_balance_armor_regen, F g_balance_armor_regenlinear, F g_balance_armor_regenstable,
        F g_balance_armor_rot, F g_balance_armor_rotlinear, F g_balance_armor_rotstable, F g_balance_armor_limit,
        F g_balance_health_limit, F g_balance_health_regen, F g_balance_health_regenlinear, F g_balance_health_regenstable,
        F g_balance_health_rot, F g_balance_health_rotlinear, F g_balance_health_rotstable,
        F g_balance_pause_armor_rot_spawn, F g_balance_pause_fuel_rot_spawn, F g_balance_pause_health_regen_spawn,
        F g_balance_pause_health_rot_spawn,
        F g_player_obituary, F g_forced_respawn, F g_teamdamage_resetspeed, F g_reset_on_join, F g_player_pushfactor,
        F g_player_body_pitch_maxangle, F g_player_team_collisions, F g_player_damage_screen_effects,
        F g_player_damage_punchangle, F g_player_corpse_health_limit, F g_player_corpse_fade_time,
        F sv_notification_type, F g_spawnshieldtime, F g_spawnfrags, F g_spawnsound, F g_reset_on_join,
        F g_endmatch_on_leave, F sv_autotaunt, F sv_taunt, F sv_loddistance1, F sv_loddistance2,
        // The player's box.
        S sv_announcer_extra_pushfrag,
        F sv_announcer_extra_doublekill_interval,
        S sv_announcer_extra_doublekill,
        S sv_announcer_extra_firstblood,
        S sv_sound_frag,
        F bot_taunt, F bot_talk, F g_maxpushtime, F g_playerclip_collisions,
    ]
);

/// `player_init` (`server/player.qc`), run once a map: the players'
/// sounds and bodies set up (`player_sound_init`, `player_body_init`),
/// their settings copied from their cvars (respawning, health and
/// armour over time, damage, spawning, taunts, the models' LOD
/// distances: the second off, 2^30, unless beyond the first), the
/// player debris precached the first time, the player's box and view
/// height (`g_player_maxsxy`, `g_player_maxsz`, `g_player_view_ofs` and
/// the crouching ones), and the extra announcer sounds and frag sound
/// precached (each extra one announced in the log). Switched by
/// `sv_rust_player_init`.
pub(super) const PLAYER_INIT: Rule = Rule {
    function: "player_init",
    cvar: "sv_rust_player_init",
    code: 0x9a030e6596b5fd60,
    parms: &[],
    returns: 0,
    fields: &[],
    globals: PLAYER_INIT_LISTS.0,
    calls: &["cvar", "str_unzone_ifneeded", "cvar_string_zone_ifneeded", "precache_sound", "player_sound_init", "player_body_init", "debris_precache", "print"],
    strings: PLAYER_INIT_LISTS.1,
    run: RuleRun::Acts(player_init),
};

/// `void()`.
fn player_init(env: &mut RuleEnv, _: &[[u32; 3]]) -> anyhow::Result<Option<[u32; 3]>> {
    use rexuiz_game::quakec::{add, scale};
    const G_DONE: usize = 0;
    const G_VIEW_OFS: usize = 1;
    const G_MIN: usize = 2;
    const G_MAX: usize = 3;
    const G_CROUCH_VIEW_OFS: usize = 4;
    const G_CROUCH_MIN: usize = 5;
    const G_CROUCH_MAX: usize = 6;
    const S_VIEW_OFS: usize = 0;
    const S_MAXSXY: usize = 1;
    const S_MAXSZ: usize = 2;
    const S_CROUCH_VIEW_OFS: usize = 3;
    const S_CROUCH_MAXSZ: usize = 4;
    const S_PUSHFRAG: usize = 5;
    const S_DOUBLEKILL: usize = 6;
    const S_FIRSTBLOOD: usize = 7;
    const S_NEWLINE: usize = 8;
    const F_CVAR: usize = 0;
    const F_UNZONE: usize = 1;
    const F_ZONE: usize = 2;
    const F_PRECACHE_SOUND: usize = 3;
    const F_SOUND_INIT: usize = 4;
    const F_BODY_INIT: usize = 5;
    const F_DEBRIS_PRECACHE: usize = 6;
    const F_PRINT: usize = 7;
    /// `sv_loddistance2` when not beyond the first: LOD 2 off.
    const LOD_OFF: f32 = 1_073_741_824.0;
    let (globals, _, kinds) = PLAYER_INIT_LISTS;
    let (g0, s0) = (globals.len() - kinds.len(), PLAYER_INIT_LISTS.1.len() - kinds.len());
    // A step's number, by its global's name (the first, for
    // `g_reset_on_join`).
    let step = |name: &str| globals[g0..].iter().position(|&n| n == name).expect("a step");
    let value = |env: &RuleEnv, name: &str| env.global(g0 + step(name));
    let calls = StepCalls { cvar: F_CVAR, unzone: Some(F_UNZONE), zone: Some(F_ZONE), precache_sound: Some(F_PRECACHE_SOUND), physics_cvar: None, cvar_string: None, stov: None };
    let steps = |env: &mut RuleEnv, from: &str, to: &str| run_steps(env, kinds, step(from)..step(to) + 1, g0, s0, &calls);
    env.call(F_SOUND_INIT, &[])?;
    env.call(F_BODY_INIT, &[])?;
    steps(env, "g_respawn_delay", "g_fullbrightplayers")?;
    if !Vm::truth(env.global(G_DONE)) {
        steps(env, "g_player_debris", "g_player_debris")?;
        let debris = value(env, "g_player_debris");
        env.call(F_DEBRIS_PRECACHE, &[[debris, 0, 0]])?;
    }
    steps(env, "g_player_death_sound", "sv_loddistance2")?;
    let cvar = |env: &mut RuleEnv, s: usize| -> anyhow::Result<f32> {
        let name = env.string(s);
        Ok(f32::from_bits(env.call(F_CVAR, &[name])?[0]))
    };
    // `'0 0 1' * v`, `'-1 -1 0' * v + '0 0 -24'`, `'1 1 0' * xy + '0 0 1' * z`.
    let up = |v: f32| scale([0.0, 0.0, 1.0], v);
    let low = |xy: f32| add(scale([-1.0, -1.0, 0.0], xy), [0.0, 0.0, -24.0]);
    let high = |xy: f32, z: f32| add(scale([1.0, 1.0, 0.0], xy), scale([0.0, 0.0, 1.0], z));
    let v = cvar(env, S_VIEW_OFS)?;
    env.set_global_vec(G_VIEW_OFS, up(v));
    let xy = cvar(env, S_MAXSXY)?;
    env.set_global_vec(G_MIN, low(xy));
    let (xy, z) = (cvar(env, S_MAXSXY)?, cvar(env, S_MAXSZ)?);
    env.set_global_vec(G_MAX, high(xy, z));
    let v = cvar(env, S_CROUCH_VIEW_OFS)?;
    env.set_global_vec(G_CROUCH_VIEW_OFS, up(v));
    let xy = cvar(env, S_MAXSXY)?;
    env.set_global_vec(G_CROUCH_MIN, low(xy));
    let (xy, z) = (cvar(env, S_MAXSXY)?, cvar(env, S_CROUCH_MAXSZ)?);
    env.set_global_vec(G_CROUCH_MAX, high(xy, z));
    let lod2 = g0 + step("sv_loddistance2");
    if env.global_float(lod2) <= f32::from_bits(value(env, "sv_loddistance1")) {
        env.set_global_float(lod2, LOD_OFF);
    }
    // `EXTRA_ANNOUNCER(x)`: the sound cached, precached and logged.
    let announcer = |env: &mut RuleEnv, name: &str, text: usize| -> anyhow::Result<()> {
        steps(env, name, name)?;
        let sound = value(env, name);
        if !env.vm.string(sound as i32).is_empty() {
            env.call(F_PRECACHE_SOUND, &[[sound, 0, 0]])?;
            let (text, newline) = (env.string(text), env.string(S_NEWLINE));
            env.call(F_PRINT, &[text, [sound, 0, 0], newline])?;
        }
        Ok(())
    };
    announcer(env, "sv_announcer_extra_pushfrag", S_PUSHFRAG)?;
    steps(env, "sv_announcer_extra_doublekill_interval", "sv_announcer_extra_doublekill_interval")?;
    if Vm::truth(value(env, "sv_announcer_extra_doublekill_interval")) {
        announcer(env, "sv_announcer_extra_doublekill", S_DOUBLEKILL)?;
    }
    announcer(env, "sv_announcer_extra_firstblood", S_FIRSTBLOOD)?;
    steps(env, "sv_sound_frag", "sv_sound_frag")?;
    let frag = value(env, "sv_sound_frag");
    if !env.vm.string(frag as i32).is_empty() {
        env.call(F_PRECACHE_SOUND, &[[frag, 0, 0]])?;
    }
    steps(env, "bot_taunt", "g_playerclip_collisions")?;
    env.set_global_float(G_DONE, 1.0);
    Ok(Some([env.vm.globals[0]; 3]))
}

/// The lists of `weapon_init`.
const WEAPON_INIT_LISTS: (&[&str], &[&str], &[Cache]) = cvar_steps!(
    globals: ["self", "weapon_info_chain"],
    strings: [],
    steps: [
        F g_balance_weaponswitchdelay, F g_projectiles_newton_style_2_minfactor, F g_projectiles_newton_style_2_maxfactor,
        F sv_qcweaponanimation, F g_weaponspeedfactor, F g_weaponratefactor,
        F g_shootfromcenter, F g_shootfromeye, F g_shootforward, F g_projectiles_newton_style,
        F g_norecoil, F g_recoil_extra, F g_recoil_extra_crouch_factor, F g_recoil_extra_fly_factor,
        F g_recoil_extra_spread, F g_recoil_extra_spread_crouch_factor, F g_recoil_extra_spread_fly_factor,
        F g_weapon_throw_mode, F g_weapon_throw_noammo, F g_weapon_thrown_lifetime,
        F g_weapon_pickup_no_ammo, F g_weapon_switch_to_empty, F g_showweaponspawns, F sv_debug_weapon_tags,
        F g_weapon_ammo_shells_low, F g_weapon_ammo_rockets_low, F g_weapon_ammo_bullets_low, F g_weapon_ammo_cells_low,
        F g_weapon_ammo_warning,
        // `g_weapon_ammo_warning` bounded to 0..2.
        V sv_qcanimation_melee_morph1angles, V sv_qcanimation_melee_morph2angles,
        V sv_qcanimation_melee_morph1origin, V sv_qcanimation_melee_morph2origin,
        V sv_qcanimation_melee2_morph1angles, V sv_qcanimation_melee2_morph2angles,
        V sv_qcanimation_melee2_morph1origin, V sv_qcanimation_melee2_morph2origin,
        V sv_qcanimation_melee_exterior,
    ]
);

/// `weapon_init` (`server/weapon.qc`), run once a map: the weapons'
/// common settings copied from their cvars (switch delay, projectiles,
/// where shots start, recoil, throwing, low-ammunition warnings, bounded
/// to 0..2), the melee animation's angles and offsets, then each
/// weapon's own settings (its `weapon_func` asked for
/// `WEAPON_REQUEST_CVAR_CACHE`, as `self`), the melee and bullets set
/// up and the three bullet projectiles registered.
/// Switched by `sv_rust_weapon_init`.
pub(super) const WEAPON_INIT: Rule = Rule {
    function: "weapon_init",
    cvar: "sv_rust_weapon_init",
    code: 0x66521a78ada4206f,
    parms: &[],
    returns: 0,
    fields: &["enemy", "weapon", "weapon_func"],
    globals: WEAPON_INIT_LISTS.0,
    calls: &["cvar", "cvar_string", "vm_stov", "weapon_melee_init", "bullet_init", "projectile_register_auto"],
    strings: WEAPON_INIT_LISTS.1,
    run: RuleRun::Acts(weapon_init),
};

/// `void(void)`.
fn weapon_init(env: &mut RuleEnv, _: &[[u32; 3]]) -> anyhow::Result<Option<[u32; 3]>> {
    use rexuiz_game::quakec::bound;
    const ENEMY: usize = 0;
    const WEAPON: usize = 1;
    const WEAPON_FUNC: usize = 2;
    const G_SELF: usize = 0;
    const G_CHAIN: usize = 1;
    const F_CVAR: usize = 0;
    const F_CVAR_STRING: usize = 1;
    const F_STOV: usize = 2;
    const F_MELEE_INIT: usize = 3;
    const F_BULLET_INIT: usize = 4;
    const F_PROJECTILE_REGISTER: usize = 5;
    /// `WEAPON_REQUEST_CVAR_CACHE` (`server/weapon.qh`).
    const CVAR_CACHE_REQUEST: f32 = 10.0;
    /// `PROJECTILE_BULLET`, `PROJECTILE_BULLET_GLOWING`,
    /// `PROJECTILE_BULLET_BIG` (`client-server/projectile.qh`), in the
    /// QuakeC's order.
    const BULLETS: [f32; 3] = [1.0, 3.0, 2.0];
    let (globals, _, kinds) = WEAPON_INIT_LISTS;
    let (g0, s0) = (globals.len() - kinds.len(), WEAPON_INIT_LISTS.1.len() - kinds.len());
    let step = |name: &str| globals[g0..].iter().position(|&n| n == name).expect("a step");
    let calls = StepCalls { cvar: F_CVAR, unzone: None, zone: None, precache_sound: None, physics_cvar: None, cvar_string: Some(F_CVAR_STRING), stov: Some(F_STOV) };
    let warning = step("g_weapon_ammo_warning");
    run_steps(env, kinds, 0..warning + 1, g0, s0, &calls)?;
    let bounded = bound(0.0, env.global_float(g0 + warning), 2.0);
    env.set_global_float(g0 + warning, bounded);
    run_steps(env, kinds, warning + 1..kinds.len(), g0, s0, &calls)?;
    // `WEAPON_INFO_FOR_EACH(self)`: each weapon info as `self`.
    let saved = env.global(G_SELF);
    let mut e = env.global(G_CHAIN);
    env.set_global(G_SELF, e);
    while Vm::truth(e) {
        if env.field_true(e, WEAPON)? {
            let f = env.field(e, WEAPON_FUNC)?;
            env.call_function(f as usize, &[arg(CVAR_CACHE_REQUEST)])?;
        }
        // The loop reads `self` again: a request could have changed it.
        let me = env.global(G_SELF);
        e = env.field(me, ENEMY)?;
        env.set_global(G_SELF, e);
    }
    env.set_global(G_SELF, saved);
    env.call(F_MELEE_INIT, &[])?;
    env.call(F_BULLET_INIT, &[])?;
    for id in BULLETS {
        env.call(F_PROJECTILE_REGISTER, &[arg(id), [0; 3]])?;
    }
    Ok(Some([env.vm.globals[0]; 3]))
}

/// One `WEAPON_REGISTER` of `weapon_register_weapons`: the weapon's
/// number, its function (a place in the rule's calls), its ammunition
/// (`ITEM_*`), impulse, normal weapon (1, -1 hidden, 0 neither), whether
/// it can climb, its bot rating (a place in the rule's globals, or none),
/// and its model, short and full names (places in the rule's strings).
struct Register {
    id: f32,
    func: usize,
    ammo: f32,
    impulse: f32,
    normal: f32,
    climb: f32,
    rating: Option<usize>,
    names: [usize; 3],
}

/// `weapon_register_weapons`' calls, functions and strings.
const REGISTER_CALLS: &[&str] = &[
    "weapon_register",
    "weapon_dummy_func",
    "weapon_laser",
    "weapon_shotgun",
    "weapon_uzi",
    "weapon_grenadelauncher",
    "weapon_electro",
    "weapon_crylink",
    "weapon_nex",
    "weapon_hagar",
    "weapon_rocketlauncher",
    "weapon_porto",
    "weapon_hook",
    "weapon_hlac",
    "weapon_tuba",
    "weapon_campingrifle",
    "weapon_fireball",
    "weapon_flak",
    "weapon_supershotgun",
    "weapon_zapper",
    "weapon_pryaxe",
    "weapon_chainsaw",
];
const REGISTER_STRINGS: &[&str] = &[
    "dummy", "Dummy", "laser", "Laser", "shotgun", "Shotgun", "uzi", "Machine Gun", "gl", "grenadelauncher", "Mortar", "electro",
    "Electro", "crylink", "Crylink", "nex", "Nex", "hagar", "Hagar", "rl", "rocketlauncher", "Rocket Launcher", "porto",
    "Port-O-Launch", "hookgun", "hook", "Grappling Hook", "hlac", "Heavy Laser Assault Cannon", "tuba", "@!#%'n Tuba",
    "campingrifle", "Rifle", "fireball", "Fireball", "rtzflak", "flak", "Flak Cannon", "supershotgun", "SuperShotgun",
    "zapper", "Zapper", "pryaxe2", "pryaxe", "PryAxe", "chainsaw", "Chainsaw",
];

/// `weapon_register_weapons` (`menu-server/weapon.qc`), run once a map:
/// each weapon registered (`weapon_register`), in the program's order,
/// with its number, function, ammunition, impulse, flags, bot rating
/// and names; with RocketMinsta on (`rm_active`), the Flak Cannon and
/// the PryAxe instead of the SuperShotgun and the Chainsaw.
/// Switched by `sv_rust_weapon_init`.
pub(super) const WEAPON_REGISTER_WEAPONS: Rule = Rule {
    function: "weapon_register_weapons",
    cvar: "sv_rust_weapon_init",
    code: 0xb87d86d1cd0945a6,
    parms: &[],
    returns: 0,
    fields: &[],
    globals: &["rm_active", "BOT_PICKUP_RATING_LOW", "BOT_PICKUP_RATING_MID", "BOT_PICKUP_RATING_HIGH"],
    calls: REGISTER_CALLS,
    strings: REGISTER_STRINGS,
    run: RuleRun::Acts(weapon_register_weapons),
};

/// `void(void)`.
fn weapon_register_weapons(env: &mut RuleEnv, _: &[[u32; 3]]) -> anyhow::Result<Option<[u32; 3]>> {
    const G_RM_ACTIVE: usize = 0;
    const LOW: Option<usize> = Some(1);
    const MID: Option<usize> = Some(2);
    const HIGH: Option<usize> = Some(3);
    const F_REGISTER: usize = 0;
    /// `ITEM_SHELLS`, `ITEM_NAILS`, `ITEM_ROCKETS`, `ITEM_CELLS`.
    const SHELLS: f32 = 256.0;
    const NAILS: f32 = 512.0;
    const ROCKETS: f32 = 1024.0;
    const CELLS: f32 = 2048.0;
    let call = |func: &str| REGISTER_CALLS.iter().position(|&n| n == func).expect("a call");
    let text = |t: &str| REGISTER_STRINGS.iter().position(|&n| n == t).expect("a string");
    let w = |id: f32, func: &str, ammo: f32, impulse: f32, normal: f32, climb: f32, rating: Option<usize>, names: [&str; 3]| Register {
        id,
        func: call(func),
        ammo,
        impulse,
        normal,
        climb,
        rating,
        names: names.map(text),
    };
    let rm = Vm::truth(env.global(G_RM_ACTIVE));
    let weapons = [
        w(0.0, "weapon_dummy_func", 0.0, -1.0, 0.0, 0.0, None, ["dummy", "dummy", "Dummy"]),
        w(1.0, "weapon_laser", 0.0, 1.0, 1.0, 1.0, None, ["laser", "laser", "Laser"]),
        w(2.0, "weapon_shotgun", SHELLS, 2.0, 1.0, 0.0, LOW, ["shotgun", "shotgun", "Shotgun"]),
        w(3.0, "weapon_uzi", NAILS, 3.0, 1.0, 0.0, MID, ["uzi", "uzi", "Machine Gun"]),
        w(4.0, "weapon_grenadelauncher", ROCKETS, 4.0, 1.0, 1.0, MID, ["gl", "grenadelauncher", "Mortar"]),
        w(5.0, "weapon_electro", CELLS, 5.0, 1.0, 0.0, MID, ["electro", "electro", "Electro"]),
        w(6.0, "weapon_crylink", CELLS, 6.0, 1.0, 0.0, MID, ["crylink", "crylink", "Crylink"]),
        w(7.0, "weapon_nex", CELLS, 7.0, 1.0, 0.0, HIGH, ["nex", "nex", "Nex"]),
        w(8.0, "weapon_hagar", ROCKETS, 8.0, 1.0, 1.0, MID, ["hagar", "hagar", "Hagar"]),
        w(9.0, "weapon_rocketlauncher", ROCKETS, 9.0, 1.0, 1.0, HIGH, ["rl", "rocketlauncher", "Rocket Launcher"]),
        w(10.0, "weapon_porto", 0.0, 0.0, 0.0, 0.0, None, ["porto", "porto", "Port-O-Launch"]),
        w(12.0, "weapon_hook", CELLS, 0.0, 0.0, 1.0, None, ["hookgun", "hook", "Grappling Hook"]),
        w(13.0, "weapon_hlac", CELLS, 6.0, 1.0, 0.0, MID, ["hlac", "hlac", "Heavy Laser Assault Cannon"]),
        w(14.0, "weapon_tuba", 0.0, 1.0, -1.0, 0.0, MID, ["tuba", "tuba", "@!#%'n Tuba"]),
        w(15.0, "weapon_campingrifle", NAILS, 3.0, 1.0, 0.0, MID, ["campingrifle", "campingrifle", "Rifle"]),
        w(16.0, "weapon_fireball", ROCKETS, 9.0, 1.0, 0.0, MID, ["fireball", "fireball", "Fireball"]),
        if rm {
            w(17.0, "weapon_flak", SHELLS, 8.0, 1.0, 0.0, MID, ["rtzflak", "flak", "Flak Cannon"])
        } else {
            w(17.0, "weapon_supershotgun", SHELLS, 8.0, 1.0, 0.0, MID, ["supershotgun", "supershotgun", "SuperShotgun"])
        },
        w(18.0, "weapon_zapper", CELLS, 5.0, 1.0, 0.0, MID, ["zapper", "zapper", "Zapper"]),
        if rm {
            w(19.0, "weapon_pryaxe", 0.0, 1.0, 1.0, 0.0, MID, ["pryaxe2", "pryaxe", "PryAxe"])
        } else {
            w(19.0, "weapon_chainsaw", 0.0, 1.0, 1.0, 0.0, MID, ["chainsaw", "chainsaw", "Chainsaw"])
        },
    ];
    for r in weapons {
        let rating = r.rating.map_or(0.0, |g| env.global_float(g));
        let func = env.function(r.func);
        let [model, short, name] = r.names.map(|k| env.string(k));
        let args = [arg(r.id), [func, 0, 0], arg(r.ammo), arg(r.impulse), arg(r.normal), arg(r.climb), arg(rating), model, short, name];
        env.call(F_REGISTER, &args)?;
    }
    Ok(Some([env.vm.globals[0]; 3]))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The steps' lists line up: one global and one cvar name per step,
    /// after the extra ones, and the `g_ghost_items` step last.
    #[test]
    fn item_init_lists_line_up() {
        let (globals, strings, kinds) = ITEM_INIT_LISTS;
        assert_eq!(globals.len() - kinds.len(), 10);
        assert_eq!(strings.len() - kinds.len(), 7);
        assert_eq!(globals.last(), Some(&"g_ghost_items"));
        assert_eq!(strings.last(), Some(&"g_ghost_items"));
        assert_eq!(kinds.iter().filter(|&&k| k == Cache::Z).count(), 1);
        // 98 `CVAR_CACHE`s and the mushroom sound.
        assert_eq!(kinds.len(), 99);
    }

    /// The same for `physics_init`, whose steps are found by name: each
    /// global once, the overbounce sound last.
    #[test]
    fn physics_init_lists_line_up() {
        let (globals, strings, kinds) = PHYSICS_INIT_LISTS;
        assert_eq!(globals.len() - kinds.len(), 13);
        assert_eq!(strings.len() - kinds.len(), 9);
        let steps = &globals[13..];
        for (i, name) in steps.iter().enumerate() {
            assert_eq!(steps.iter().position(|n| n == name), Some(i), "{name} twice");
        }
        assert_eq!(strings.last(), Some(&"sv_overbounce_sound"));
        assert_eq!(kinds.last(), Some(&Cache::S));
        assert_eq!(strings[9 + steps.iter().position(|&n| n == "g_waterfriction").unwrap()], "sv_waterfriction");
    }

    /// `player_init`'s: `g_reset_on_join` twice, as the QuakeC caches it.
    #[test]
    fn player_init_lists_line_up() {
        let (globals, strings, kinds) = PLAYER_INIT_LISTS;
        assert_eq!(globals.len() - kinds.len(), 7);
        assert_eq!(strings.len() - kinds.len(), 9);
        assert_eq!(globals.iter().filter(|&&n| n == "g_reset_on_join").count(), 2);
        assert_eq!(strings.last(), Some(&"g_playerclip_collisions"));
    }
}

/// The lists of `powerup_init`.
const POWERUP_INIT_LISTS: (&[&str], &[&str], &[Cache]) = cvar_steps!(
    globals: ["powerup_init_done", "plugin_chain_player_clear", "powerup_player_clear_next"],
    strings: [],
    steps: [
        F g_powerup_akimbo_droppable, F g_powerup_strength_droppable, F g_powerup_invisibility_droppable,
        F g_powerup_shield_droppable, F g_powerup_speed_droppable, F g_powerup_speed_factor,
        F g_powerup_invisibility_full_distance, F g_balance_powerup_invincible_takedamage,
        F g_balance_powerup_invincible_takehurtdamage, F g_balance_powerup_strength_damage,
        F g_balance_powerup_strength_force, F g_balance_powerup_strength_selfdamage,
        F g_balance_powerup_strength_selfforce,
    ]
);

/// `powerup_init` (`server/powerup.qc`), once a map, at the first
/// powerup spawned: the powerups' settings copied from their cvars
/// (drops, speed, invisibility, the shield's and strength's damage and
/// force), and the drops at death hooked on the players' clear
/// (`powerup_player_clear`). Switched by `sv_rust_powerup_init`.
pub(super) const POWERUP_INIT: Rule = Rule {
    function: "powerup_init",
    cvar: "sv_rust_powerup_init",
    code: 0x86759e774c4a7678,
    parms: &[],
    returns: 0,
    fields: &[],
    globals: POWERUP_INIT_LISTS.0,
    calls: &["cvar", "powerup_player_clear"],
    strings: POWERUP_INIT_LISTS.1,
    run: RuleRun::Acts(powerup_init),
};

/// `void()`.
fn powerup_init(env: &mut RuleEnv, _: &[[u32; 3]]) -> anyhow::Result<Option<[u32; 3]>> {
    const G_DONE: usize = 0;
    const G_CHAIN: usize = 1;
    const G_NEXT: usize = 2;
    const F_CVAR: usize = 0;
    const F_CLEAR: usize = 1;
    if Vm::truth(env.global(G_DONE)) {
        return Ok(Some([env.vm.globals[0]; 3]));
    }
    env.set_global_float(G_DONE, 1.0);
    let kinds = POWERUP_INIT_LISTS.2;
    let (g0, s0) = (POWERUP_INIT_LISTS.0.len() - kinds.len(), POWERUP_INIT_LISTS.1.len() - kinds.len());
    let calls = StepCalls { cvar: F_CVAR, unzone: None, zone: None, precache_sound: None, physics_cvar: None, cvar_string: None, stov: None };
    run_steps(env, kinds, 0..kinds.len(), g0, s0, &calls)?;
    env.set_global(G_NEXT, env.global(G_CHAIN));
    let f = env.function(F_CLEAR);
    env.set_global(G_CHAIN, f);
    Ok(Some([env.vm.globals[0]; 3]))
}

/// The lists of `hook_init`.
const HOOK_INIT_LISTS: (&[&str], &[&str], &[Cache]) = cvar_steps!(
    globals: ["HOOK_ABILITY"],
    strings: ["", "hook"],
    steps: [
        F g_balance_grapplehook_airfriction, F g_balance_grapplehook_break_damage, F g_balance_grapplehook_damage,
        F g_balance_grapplehook_damage_interval, F g_balance_grapplehook_dontpull, F g_balance_grapplehook_force_rubber,
        F g_balance_grapplehook_force_rubber_overstretch, F g_balance_grapplehook_gravity, F g_balance_grapplehook_health,
        F g_balance_grapplehook_length_min, F g_balance_grapplehook_speed_fly, F g_balance_grapplehook_speed_pull,
        F g_balance_grapplehook_stretch, F g_balance_grapplehook_onground_pullfactor, F g_balance_grapplehook_team_friendly,
        F g_grappling_hook_tarzan, F g_grappling_hook,
        S sv_announcer_extra_hooked,
    ]
);

/// `hook_init(float force)` (`server/hook.qc`), at each map's start and
/// at the hook weapon's precache (`force`): the grappling hook's
/// settings copied from their cvars, the announcer's hooked sound
/// precached. With the off-hand hook (`g_grappling_hook`) it is set up
/// at once (`hook_init_common`); else the `hook` ability is registered
/// (`HOOK_ABILITY`), and the hook set up only when forced. Switched by
/// `sv_rust_hook_init`.
pub(super) const HOOK_INIT: Rule = Rule {
    function: "hook_init",
    cvar: "sv_rust_hook_init",
    code: 0xe7bf3c016d44a1f2,
    parms: &[1],
    returns: 0,
    fields: &[],
    globals: HOOK_INIT_LISTS.0,
    calls: &["cvar", "str_unzone_ifneeded", "cvar_string_zone_ifneeded", "precache_sound", "hook_init_common", "ability_register", "hook_ability_init"],
    strings: HOOK_INIT_LISTS.1,
    run: RuleRun::Acts(hook_init),
};

/// `void(float force)`.
fn hook_init(env: &mut RuleEnv, args: &[[u32; 3]]) -> anyhow::Result<Option<[u32; 3]>> {
    const G_ABILITY: usize = 0;
    const S_EMPTY: usize = 0;
    const S_HOOK: usize = 1;
    const F_CVAR: usize = 0;
    const F_UNZONE: usize = 1;
    const F_ZONE: usize = 2;
    const F_PRECACHE_SOUND: usize = 3;
    const F_COMMON: usize = 4;
    const F_REGISTER: usize = 5;
    const F_ABILITY_INIT: usize = 6;
    let kinds = HOOK_INIT_LISTS.2;
    let (g0, s0) = (HOOK_INIT_LISTS.0.len() - kinds.len(), HOOK_INIT_LISTS.1.len() - kinds.len());
    let calls = StepCalls { cvar: F_CVAR, unzone: Some(F_UNZONE), zone: Some(F_ZONE), precache_sound: None, physics_cvar: None, cvar_string: None, stov: None };
    run_steps(env, kinds, 0..kinds.len(), g0, s0, &calls)?;
    // The last two steps: `g_grappling_hook`, `sv_announcer_extra_hooked`.
    let (grappling, announcer) = (g0 + kinds.len() - 2, g0 + kinds.len() - 1);
    let sound = env.global(announcer);
    if env.vm.string(sound as i32) != env.vm.string(env.string(S_EMPTY)[0] as i32) {
        env.call(F_PRECACHE_SOUND, &[[sound, 0, 0]])?;
    }
    if !Vm::truth(env.global(grappling)) {
        let (name, init) = (env.string(S_HOOK), env.function(F_ABILITY_INIT));
        let ability = env.call(F_REGISTER, &[name, [init, 0, 0]])?[0];
        env.set_global(G_ABILITY, ability);
        if !Vm::truth(args[0][0]) {
            return Ok(Some([env.vm.globals[0]; 3]));
        }
    }
    env.call(F_COMMON, &[])?;
    Ok(Some([env.vm.globals[0]; 3]))
}
