//! Entity helpers of `server/entity.qc`, behind `sv_rust_entity_helpers`:
//! dropping to the floor once all is spawned, the per-player copies
//! made after a spawn function (`SV_OnEntityPostSpawnFunction`), angles
//! brought near others, removal from a linked list, a replaced spawn
//! function's class name, and a random place on the map.
//!
//! Compatibility kept from the QuakeC as compiled:
//! - `x / 360` is compiled as `x * 0.0027777778` (the nearest float to
//!   1/360), which differs from a division in its last bit;
//! - `repl == ""` compares the texts (`EQ_S`): a null string is empty;
//! - `e.flags &= ~FLAG_ONGROUND` is `flags & -513` on integers;
//! - `entity_move_to_random_location` counts a failed attempt with its
//!   `continue`, and leaves the last trace in the `trace_` globals.

use super::{arg, ent, vec3};
use crate::vm::{Rule, RuleEnv, RuleRun, Vm};
use rexuiz_game::quakec::{add, bitand, bitor, scale, sub};

/// A void function's result: the return slot left as it is.
fn void(env: &RuleEnv) -> anyhow::Result<Option<[u32; 3]>> {
    Ok(Some([env.vm.globals[0]; 3]))
}

/// A float result of a call.
fn f(v: [u32; 3]) -> f32 {
    f32::from_bits(v[0])
}

/// `INITPRIO_DROPTOFLOOR`: a value of the `INITPRIO_` enum.
const INITPRIO_DROPTOFLOOR: f32 = 5.0;

/// `1 / 360` as the QuakeC compiler stored it.
const INV_360: f32 = f32::from_bits(0x3b36_0b61);

/// `void(void) entity_droptofloor_handler`: the entity dropped to the
/// floor (`droptofloor`), its `dropped_origin` where it landed.
pub(super) const ENTITY_DROPTOFLOOR_HANDLER: Rule = Rule {
    function: "entity_droptofloor_handler",
    cvar: "sv_rust_entity_helpers",
    code: 0x1963fe07f1902b5b,
    parms: &[],
    returns: 0,
    fields: &["dropped_origin", "origin"],
    globals: &["self"],
    calls: &["vm_droptofloor"],
    strings: &[],
    run: RuleRun::Acts(|env, _| {
        env.call(0, &[])?;
        let me = env.global(0);
        let origin = env.field_vec(me, 1)?;
        env.set_field_vec(me, 0, origin)?;
        void(env)
    }),
};

/// `void(void) entity_droptofloor`: [`ENTITY_DROPTOFLOOR_HANDLER`] once
/// all is spawned (`INITPRIO_DROPTOFLOOR`).
pub(super) const ENTITY_DROPTOFLOOR: Rule = Rule {
    function: "entity_droptofloor",
    cvar: "sv_rust_entity_helpers",
    code: 0x53913029906bbe08,
    parms: &[],
    returns: 0,
    fields: &[],
    globals: &["self"],
    calls: &["entity_initialize", "entity_droptofloor_handler"],
    strings: &[],
    run: RuleRun::Acts(|env, _| {
        let handler = env.function(1);
        env.call(0, &[ent(env.global(0)), [handler, 0, 0], arg(INITPRIO_DROPTOFLOOR)])?;
        void(env)
    }),
};

/// `void(void) entity_spawn_post` (the engine's
/// `SV_OnEntityPostSpawnFunction`), after an entity's spawn function:
/// - for the world, `g_per_player_entities` read into
///   `entity_per_player_entities`;
/// - with per-player entities, unless `entity_not_per_player`, an entity
///   that is solid (or any with `entity_per_player_force`) exists only
///   for the first client slot, and a copy of it is made for each other
///   slot up to `client_max_count`, each set up again by the entity's
///   pending initializers (the `initialize_entity` entities whose
///   `enemy` it is, in the reverse order found).
pub(super) const SV_ONENTITYPOSTSPAWNFUNCTION: Rule = Rule {
    function: "SV_OnEntityPostSpawnFunction",
    cvar: "sv_rust_entity_helpers",
    code: 0x75fa9c385a8bb3d5,
    parms: &[],
    returns: 0,
    fields: &["solid", "classname", "enemy", "aiment", "existsonlyfor", "origin", "think", "cnt"],
    globals: &["self", "entity_per_player_entities", "entity_not_per_player", "entity_per_player_force", "client_max_count"],
    calls: &["cvar", "find", "nextent", "vm_num_for_edict", "spawn", "copyentity", "setorigin", "entity_initialize"],
    strings: &["initialize_entity", "g_per_player_entities"],
    run: RuleRun::Acts(|env, _| {
        const SOLID: usize = 0;
        const CLASSNAME: usize = 1;
        const ENEMY: usize = 2;
        const AIMENT: usize = 3;
        const EXISTSONLYFOR: usize = 4;
        const ORIGIN: usize = 5;
        const THINK: usize = 6;
        const CNT: usize = 7;
        let me = env.global(0);
        if !Vm::truth(me) {
            let v = env.call(0, &[env.string(1)])?;
            env.set_global(1, v[0]);
            return void(env);
        }
        if !Vm::truth(env.global(1)) {
            return void(env);
        }
        if Vm::truth(env.global(2)) {
            return void(env);
        }
        if !(env.field_float(me, SOLID)? != 0.0 || Vm::truth(env.global(3))) {
            return void(env);
        }
        let oldself = me;
        let mut initializer = 0;
        let classname = env.field_ofs(CLASSNAME);
        let mut e = 0;
        loop {
            e = env.call(1, &[ent(e), [classname, 0, 0], env.string(0)])?[0];
            if e == 0 {
                break;
            }
            if env.field(e, ENEMY)? == env.global(0) {
                env.set_field(e, AIMENT, initializer)?;
                initializer = e;
            }
        }
        let mut slot = env.call(2, &[ent(0)])?[0];
        env.set_field(env.global(0), EXISTSONLYFOR, slot)?;
        slot = env.call(2, &[ent(slot)])?[0];
        while f(env.call(3, &[ent(slot)])?) <= env.global_float(4) {
            let copy = env.call(4, &[])?[0];
            env.set_global(0, copy);
            env.call(5, &[ent(oldself), ent(copy)])?;
            let me = env.global(0);
            env.set_field(me, EXISTSONLYFOR, slot)?;
            let origin = env.field_vector(me, ORIGIN)?;
            env.call(6, &[ent(me), origin])?;
            let mut e = initializer;
            while e != 0 {
                let (think, cnt) = (env.field(e, THINK)?, env.field(e, CNT)?);
                env.call(7, &[ent(env.global(0)), [think, 0, 0], [cnt, 0, 0]])?;
                e = env.field(e, AIMENT)?;
            }
            slot = env.call(2, &[ent(slot)])?[0];
        }
        env.set_global(0, oldself);
        void(env)
    }),
};

/// `void(entity e, vector v) entity_angles_normalize`: each of `e`'s
/// angles brought within 180 degrees of `v`'s (by whole turns).
pub(super) const ENTITY_ANGLES_NORMALIZE: Rule = Rule {
    function: "entity_angles_normalize",
    cvar: "sv_rust_entity_helpers",
    code: 0x828cafcb398e5775,
    parms: &[1, 3],
    returns: 0,
    fields: &["angles"],
    globals: &[],
    calls: &["floor"],
    strings: &[],
    run: RuleRun::Acts(|env, a| {
        let e = a[0][0];
        let v = a[1].map(f32::from_bits);
        for k in 0..3 {
            let x = env.field_vec(e, 0)?[k];
            let turns = f(env.call(0, &[arg((x - v[k]) * INV_360 + 0.5)])?);
            let x = env.field_vec(e, 0)?[k];
            let mut angles = env.field_vec(e, 0)?;
            angles[k] = x - 360.0 * turns;
            env.set_field_vec(e, 0, angles)?;
        }
        void(env)
    }),
};

/// `entity(entity list, entity item, .entity linkfield)
/// entity_list_remove`: `item` taken out of the list linked by
/// `linkfield` (its previous entity linked to its next). Returns the
/// list's new head (the next one when `item` was the head).
pub(super) const ENTITY_LIST_REMOVE: Rule = Rule {
    function: "entity_list_remove",
    cvar: "sv_rust_entity_helpers",
    code: 0xd20ebcee32bde70a,
    parms: &[1, 1, 1],
    returns: 1,
    fields: &[],
    globals: &[],
    calls: &[],
    strings: &[],
    run: RuleRun::Acts(|env, a| {
        let (list, item, link) = (a[0][0], a[1][0], a[2][0]);
        let next = |env: &RuleEnv, e: u32| env.field_by_ofs(e, link);
        if list == item {
            // A field past the entity's: the QuakeC stops with its error.
            let Some(head) = next(env, list)? else { return Ok(None) };
            return Ok(Some([head, 0, 0]));
        }
        let mut e = list;
        loop {
            let Some(n) = next(env, e)? else { return Ok(None) };
            if n == 0 {
                break;
            }
            if n == item {
                let Some(after) = next(env, item)? else { return Ok(None) };
                if e == 0 {
                    // A write to the world: the QuakeC stops with its error.
                    return Ok(None);
                }
                env.set_field_by_ofs(e, link, after)?;
                return Ok(Some([list, 0, 0]));
            }
            e = n;
        }
        Ok(Some([list, 0, 0]))
    }),
};

/// `float(string repl) entity_spawn_replace`: an entity spawned as
/// another class (`repl`): its class name that of the first entity of
/// that class, else `repl` kept in the zone. Returns 0 for an empty
/// `repl`, else 1.
pub(super) const ENTITY_SPAWN_REPLACE: Rule = Rule {
    function: "entity_spawn_replace",
    cvar: "sv_rust_entity_helpers",
    code: 0x91e061565f5061c3,
    parms: &[1],
    returns: 1,
    fields: &["classname"],
    globals: &["self"],
    calls: &["find", "str_zone_ifneeded"],
    strings: &[],
    run: RuleRun::Acts(|env, a| {
        let repl = a[0][0];
        if env.vm.string(repl as i32).is_empty() {
            return Ok(Some(arg(0.0)));
        }
        if env.global(0) == 0 {
            // A write to the world: the QuakeC stops with its error.
            return Ok(None);
        }
        let classname = env.field_ofs(0);
        let e = env.call(0, &[ent(0), [classname, 0, 0], [repl, 0, 0]])?[0];
        if e != 0 {
            let name = env.field(e, 0)?;
            env.set_field(env.global(0), 0, name)?;
        } else {
            let name = env.call(1, &[[repl, 0, 0]])?[0];
            env.set_field(env.global(0), 0, name)?;
        }
        Ok(Some(arg(1.0)))
    }),
};

/// `float(entity e, float goodcontents, float badcontents, float
/// badsurfaceflags, float attempts, float maxaboveground, float
/// shiftdistance) entity_move_to_random_location`: up to `attempts`
/// tries from a random deathmatch spawn point (raised for `e`'s box),
/// `e`'s box traced towards a random direction (upwards half as much),
/// as far as a random part of the map's diagonal plus `shiftdistance`,
/// then down across the map's height: a try fails without ground below,
/// from a solid start, on bad contents or surface flags, or through a
/// `trigger_hurt` (from a point `maxaboveground` above the ground at
/// most). `e` hits `goodcontents | badcontents` meanwhile. On success
/// `e` is put on the ground found, no longer on the ground, facing away
/// from the spawn point (yaw only), and 1 is returned; else 0.
pub(super) const ENTITY_MOVE_TO_RANDOM_LOCATION: Rule = Rule {
    function: "entity_move_to_random_location",
    cvar: "sv_rust_entity_helpers",
    code: 0xa899363a5ad8fcb2,
    parms: &[1, 1, 1, 1, 1, 1, 1],
    returns: 1,
    fields: &["dphitcontentsmask", "mins", "maxs", "classname", "chain", "origin", "flags", "angles"],
    globals: &["random_selection_chosen_ent", "trace_startsolid", "trace_fraction", "trace_endpos", "trace_dphitcontents", "trace_dphitq3surfaceflags"],
    calls: &["findchain", "random_selection_init", "random_selection_add", "random", "normalize", "vlen", "vm_tracebox", "trigger_tracebox_hits_hurt", "setorigin", "vectoangles"],
    strings: &["info_player_deathmatch"],
    run: RuleRun::Acts(|env, a| {
        const MASK: usize = 0;
        const MINS: usize = 1;
        const MAXS: usize = 2;
        const CLASSNAME: usize = 3;
        const CHAIN: usize = 4;
        const ORIGIN: usize = 5;
        const FLAGS: usize = 6;
        const ANGLES: usize = 7;
        let e = a[0][0];
        let [good, bad, badsurface, attempts, maxaboveground, shift] = [1, 2, 3, 4, 5, 6].map(|k| f32::from_bits(a[k][0]));
        let mut start = [0.0f32; 3];
        let mut end = [0.0f32; 3];
        let m = env.field(e, MASK)?;
        env.set_field_float(e, MASK, bitor(good, bad as i32))?;
        let delta = sub(env.field_vec(0, MAXS)?, env.field_vec(0, MINS)?);
        let classname = env.field_ofs(CLASSNAME);
        let mut spot = env.call(0, &[[classname, 0, 0], env.string(0)])?[0];
        env.call(1, &[])?;
        while spot != 0 {
            env.call(2, &[ent(spot), arg(0.0), [0, 0, 0], arg(1.0), arg(1.0)])?;
            spot = env.field(spot, CHAIN)?;
        }
        let mut i = 0.0f32;
        while i < attempts {
            let chosen = env.global(0);
            start = env.field_vec(chosen, ORIGIN)?;
            if env.field_vec(chosen, MINS)?[2] > env.field_vec(e, MINS)?[2] {
                start[2] = start[2] - env.field_vec(e, MINS)?[2] + env.field_vec(env.global(0), MINS)?[2];
            }
            end[0] = f(env.call(3, &[])?) - 0.5;
            end[1] = f(env.call(3, &[])?) - 0.5;
            end[2] = f(env.call(3, &[])?) * 0.5;
            end = env.call(4, &[vec3(end)])?.map(f32::from_bits);
            let length = f(env.call(5, &[vec3(delta)])?);
            let distance = length * f(env.call(3, &[])?) + shift;
            end = add(start, scale(end, distance));
            let (mins, maxs) = (env.field_vector(e, MINS)?, env.field_vector(e, MAXS)?);
            env.call(6, &[vec3(start), mins, maxs, vec3(end), arg(0.0), ent(e)])?;
            end = start;
            start = env.global_vec(3);
            let (mins, maxs) = (env.field_vector(e, MINS)?, env.field_vector(e, MAXS)?);
            let down = sub(start, scale([0.0, 0.0, 1.0], delta[2]));
            env.call(6, &[vec3(start), mins, maxs, vec3(down), arg(0.0), ent(e)])?;
            if env.global_float(2) >= 1.0 || Vm::truth(env.global(1)) {
                i += 1.0;
                continue;
            }
            if bitand(env.global_float(4), bad as i32) != 0.0 || bitand(env.global_float(5), badsurface as i32) != 0.0 {
                i += 1.0;
                continue;
            }
            if env.global_float(2) * delta[2] > maxaboveground {
                start = add(env.global_vec(3), scale([0.0, 0.0, 1.0], maxaboveground));
            }
            let enddown = env.global_vec(3);
            let (mins, maxs) = (env.field_vector(e, MINS)?, env.field_vector(e, MAXS)?);
            if Vm::truth(env.call(7, &[vec3(start), mins, maxs, vec3(enddown)])?[0]) {
                i += 1.0;
                continue;
            }
            break;
        }
        env.set_field(e, MASK, m)?;
        if i < attempts {
            let endpos = vec3(env.global_vec(3));
            env.call(8, &[ent(e), endpos])?;
            let flags = bitand(env.field_float(e, FLAGS)?, -513);
            env.set_field_float(e, FLAGS, flags)?;
            let angles = env.call(9, &[vec3(sub(start, end))])?;
            env.set_field_vec(e, ANGLES, angles.map(f32::from_bits))?;
            let mut angles = env.field_vec(e, ANGLES)?;
            angles[0] = 0.0;
            env.set_field_vec(e, ANGLES, angles)?;
            let mut angles = env.field_vec(e, ANGLES)?;
            angles[2] = 0.0;
            env.set_field_vec(e, ANGLES, angles)?;
            return Ok(Some(arg(1.0)));
        }
        Ok(Some(arg(0.0)))
    }),
};
