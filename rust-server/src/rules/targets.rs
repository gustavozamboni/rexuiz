//! The map's target entities of `server/target.qc`, run in Rust under
//! `sv_rust_targets` (default 1; 0 leaves them to the QuakeC): speakers
//! used, delays, killers, teleporters used, speed changes, item gifts,
//! powerup removals, centre prints and the location names.
//!
//! The voice scripts (`target_voicescript_*`, console tokens and
//! sound paths) stay in QuakeC.
//!
//! Kept as compiled: `vlen(v) * (speed / 100)` as `speed * 0.01`
//! (single precision) times the length; `-x` as `0 - x`;
//! `ENTITY_NOT_PER_PLAYER()` as a store of `TRUE` in
//! `entity_not_per_player`.

use super::{arg, ent};
use crate::vm::{Rule, RuleEnv, RuleRun};
use rexuiz_assets::math;
use rexuiz_game::quakec::{bitand, max, min};

/// What a `void` function leaves in `OFS_RETURN`.
fn void(env: &RuleEnv) -> anyhow::Result<Option<[u32; 3]>> {
    Ok(Some([env.vm.globals[0]; 3]))
}

/// `CHAN_TRIGGER`.
const CHAN_TRIGGER: f32 = 3.0;
/// `VOL_BASE` (0.7 in single precision).
const VOL_BASE: f32 = f32::from_bits(0x3f33_3333);
/// `PRINT_CENTER`.
const PRINT_CENTER: f32 = 0.0;
/// `0.01`, the `/ 100` of `target_speed_use` folded by the compiler.
const HUNDREDTH: f32 = f32::from_bits(0x3c23_d70a);
/// `DEATH_HURTTRIGGER`.
const DEATH_HURTTRIGGER: f32 = 10003.0;
/// `INITPRIO_SETLOCATION`.
const INITPRIO_SETLOCATION: f32 = 6.0;
/// `ITEM_JETPACK` and the compiled `~ITEM_JETPACK`.
const ITEM_JETPACK: i32 = 16;
const NOT_ITEM_JETPACK: i32 = -17;
/// `FLAG_ITEM | FLAG_WEAPON`.
const FLAG_ITEM_OR_WEAPON: i32 = 8448;

/// `vlen` (builtin 12): the length in double, rounded to single.
fn vlen(v: [f32; 3]) -> f32 {
    let v = v.map(f64::from);
    (v[0] * v[0] + v[1] * v[1] + v[2] * v[2]).sqrt() as f32
}

/// `ENTITY_NOT_PER_PLAYER()`: `entity_not_per_player = TRUE`, global
/// `k`.
fn not_per_player(env: &mut RuleEnv, k: usize) {
    env.set_global_float(k, 1.0);
}

/// `void(void) spawnfunc_target_position`: only a place to aim at.
pub(super) const SPAWNFUNC_TARGET_POSITION: Rule = Rule {
    function: "spawnfunc_target_position",
    cvar: "sv_rust_targets",
    code: 0x62605406e895dd70,
    parms: &[],
    returns: 0,
    fields: &[],
    globals: &["entity_not_per_player"],
    calls: &[],
    strings: &[],
    run: RuleRun::Acts(|env, _| {
        not_per_player(env, 0);
        void(env)
    }),
};

/// `void(void) target_speaker_use`: the speaker's sound, on
/// `CHAN_TRIGGER`, at `VOL_BASE * volume`.
pub(super) const TARGET_SPEAKER_USE: Rule = Rule {
    function: "target_speaker_use",
    cvar: "sv_rust_targets",
    code: 0xbda8905cbcaa86e4,
    parms: &[],
    returns: 0,
    fields: &["noise", "volume", "atten"],
    globals: &["self"],
    calls: &["vm_sound"],
    strings: &[],
    run: RuleRun::Acts(|env, _| {
        let me = env.global(0);
        let noise = env.field(me, 0)?;
        let volume = VOL_BASE * env.field_float(me, 1)?;
        let atten = env.field(me, 2)?;
        env.call(0, &[ent(me), arg(CHAN_TRIGGER), [noise, 0, 0], arg(volume), [atten, 0, 0]])?;
        void(env)
    }),
};

/// `void(void) target_delay_init`: an untargeted delay uses itself
/// once the map is set (its `use`; a null one is the QuakeC's error).
pub(super) const TARGET_DELAY_INIT: Rule = Rule {
    function: "target_delay_init",
    cvar: "sv_rust_targets",
    code: 0x1d88eb294c92257a,
    parms: &[],
    returns: 0,
    fields: &["nottargeted", "targetname", "use"],
    globals: &["self"],
    calls: &[],
    strings: &[],
    run: RuleRun::Acts(|env, _| {
        let me = env.global(0);
        // `TARGET_IS_TARGETED`.
        if !env.field_true(me, 0)? && !env.vm.string(env.field(me, 1)? as i32).is_empty() {
            return void(env);
        }
        let using = env.field(me, 2)?;
        if using == 0 {
            return Ok(None);
        }
        env.call_function(using as usize, &[])?;
        void(env)
    }),
};

/// `void(void) spawnfunc_target_delay`: a relay using its targets
/// `wait` seconds later.
pub(super) const SPAWNFUNC_TARGET_DELAY: Rule = Rule {
    function: "spawnfunc_target_delay",
    cvar: "sv_rust_targets",
    code: 0xf8d925ff801aa26a,
    parms: &[],
    returns: 0,
    fields: &["delay", "wait", "use", "reset"],
    globals: &["self"],
    calls: &["trigger_use_targets", "target_delay_init", "entity_initialize"],
    strings: &[],
    run: RuleRun::Acts(|env, _| {
        let me = env.global(0);
        env.set_field(me, 0, env.field(me, 1)?)?;
        env.set_field(me, 2, env.function(0))?;
        env.set_field(me, 3, env.function(1))?;
        let me = env.global(0);
        env.call(2, &[ent(me), [env.function(1), 0, 0], arg(INITPRIO_SETLOCATION)])?;
        void(env)
    }),
};

/// `void(void) target_kill_use`: kills `other` if it is a creature
/// taking damage (10000 points, `DEATH_HURTTRIGGER`).
pub(super) const TARGET_KILL_USE: Rule = Rule {
    function: "target_kill_use",
    cvar: "sv_rust_targets",
    code: 0xec3e99e8d5460849,
    parms: &[],
    returns: 0,
    fields: &["iscreature", "takedamage", "origin"],
    globals: &["other", "self"],
    calls: &["damage"],
    strings: &[],
    run: RuleRun::Acts(|env, _| {
        let other = env.global(0);
        if !env.field_true(other, 0)? || !env.field_true(other, 1)? {
            return void(env);
        }
        let origin = env.field_vector(other, 2)?;
        let me = env.global(1);
        env.call(0, &[ent(other), ent(me), ent(me), arg(10000.0), arg(DEATH_HURTTRIGGER), origin, [0; 3]])?;
        void(env)
    }),
};

/// `void(void) spawnfunc_target_kill`.
pub(super) const SPAWNFUNC_TARGET_KILL: Rule = Rule {
    function: "spawnfunc_target_kill",
    cvar: "sv_rust_targets",
    code: 0xcaa76c8bb61f48f5,
    parms: &[],
    returns: 0,
    fields: &["use"],
    globals: &["entity_not_per_player", "self"],
    calls: &["target_kill_use"],
    strings: &[],
    run: RuleRun::Acts(|env, _| {
        not_per_player(env, 0);
        env.set_field(env.global(1), 0, env.function(0))?;
        void(env)
    }),
};

/// `void(void) target_teleporter_use`: its `touch` (a teleporter's)
/// with the activator as `other`, `other` restored after.
pub(super) const TARGET_TELEPORTER_USE: Rule = Rule {
    function: "target_teleporter_use",
    cvar: "sv_rust_targets",
    code: 0x2fe83dd63b191c91,
    parms: &[],
    returns: 0,
    fields: &["touch"],
    globals: &["other", "activator", "self"],
    calls: &[],
    strings: &[],
    run: RuleRun::Acts(|env, _| {
        let old = env.global(0);
        let touch = env.field(env.global(2), 0)?;
        if touch == 0 {
            return Ok(None);
        }
        env.set_global(0, env.global(1));
        env.call_function(touch as usize, &[])?;
        env.set_global(0, old);
        void(env)
    }),
};

/// `void(void) spawnfunc_target_teleporter`: a teleporter used, not
/// touched, if it has a target; a destination in any case.
pub(super) const SPAWNFUNC_TARGET_TELEPORTER: Rule = Rule {
    function: "spawnfunc_target_teleporter",
    cvar: "sv_rust_targets",
    code: 0x3edbba3de31a52b6,
    parms: &[],
    returns: 0,
    fields: &["target", "solid", "modelindex", "use", "classname"],
    globals: &["entity_not_per_player", "self"],
    calls: &["teleport_setup", "target_teleporter_use"],
    strings: &["info_teleport_destination"],
    run: RuleRun::Acts(|env, _| {
        not_per_player(env, 0);
        if !env.vm.string(env.field(env.global(1), 0)? as i32).is_empty() {
            env.call(0, &[])?;
            let me = env.global(1);
            // `VM_SOLID_NOT`.
            env.set_field_float(me, 1, 0.0)?;
            env.set_field_float(me, 2, 0.0)?;
            env.set_field(me, 3, env.function(1))?;
        }
        let me = env.global(1);
        env.set_field(me, 4, env.string(0)[0])?;
        void(env)
    }),
};

/// `void(void) target_speed_use`: sets, adds to or keeps the
/// activator's (a player's) speed along the axes its spawn flags
/// choose (4/8 x, 16/32 y, 64/128 z, positive/negative), all at once
/// (256), or along its motion; 1 makes the speed a percentage of the
/// current one, 2 adds instead of setting (and with 256 first turns
/// the chosen components the chosen way).
pub(super) const TARGET_SPEED_USE: Rule = Rule {
    function: "target_speed_use",
    cvar: "sv_rust_targets",
    code: 0x9f561208ec3447ca,
    parms: &[],
    returns: 0,
    fields: &["classname", "spawnflags", "velocity", "speed"],
    globals: &["activator", "self"],
    calls: &[],
    strings: &["player"],
    run: RuleRun::Acts(|env, _| {
        let a = env.global(0);
        if !env.field_is(a, 0, b"player")? {
            return void(env);
        }
        let me = env.global(1);
        let flags = env.field_float(me, 1)?;
        let has = |f: i32| bitand(flags, f) != 0.0;
        let mut s = if has(1) {
            vlen(env.field_vec(a, 2)?) * (env.field_float(me, 3)? * HUNDREDTH)
        } else {
            env.field_float(me, 3)?
        };
        let mut v = env.field_vec(a, 2)?;
        if has(256) {
            let mut dir = [0.0f32; 3];
            for (f, axis, sign) in [(4, 0, 1.0), (8, 0, -1.0), (16, 1, 1.0), (32, 1, -1.0), (64, 2, 1.0), (128, 2, -1.0)] {
                if has(f) {
                    let mut add = [0.0f32; 3];
                    add[axis] = sign;
                    dir = [dir[0] + add[0], dir[1] + add[1], dir[2] + add[2]];
                }
            }
            if has(2) {
                for (f, axis, up) in [(4, 0, true), (8, 0, false), (16, 1, true), (32, 1, false), (64, 2, true), (128, 2, false)] {
                    if has(f) {
                        let x = v[axis];
                        v[axis] = if up { max(&[0.0 - x, x]) } else { min(&[0.0 - x, x]) };
                        env.set_field_vec(a, 2, v)?;
                    }
                }
            }
            let n = math::normalize(dir);
            let v = env.field_vec(a, 2)?;
            env.set_field_vec(a, 2, [v[0] + n[0] * s, v[1] + n[1] * s, v[2] + n[2] * s])?;
        } else if has(252) {
            // The first flag wins.
            let (axis, sign) = [(4, 0, 1.0), (8, 0, -1.0), (16, 1, 1.0), (32, 1, -1.0), (64, 2, 1.0), (128, 2, -1.0)]
                .into_iter()
                .find(|&(f, _, _)| has(f))
                .map(|(_, axis, sign)| (axis, sign))
                .unwrap();
            v[axis] = match (has(2), sign > 0.0) {
                (true, true) => v[axis] + s,
                (true, false) => v[axis] - s,
                (false, true) => s,
                (false, false) => 0.0 - s,
            };
            env.set_field_vec(a, 2, v)?;
        } else {
            if has(2) {
                s += vlen(v);
            }
            if v == [0.0; 3] {
                return void(env);
            }
            let n = math::normalize(v);
            env.set_field_vec(a, 2, [n[0] * s, n[1] * s, n[2] * s])?;
        }
        void(env)
    }),
};

/// `void(void) spawnfunc_target_speed`.
pub(super) const SPAWNFUNC_TARGET_SPEED: Rule = Rule {
    function: "spawnfunc_target_speed",
    cvar: "sv_rust_targets",
    code: 0x8e5a6caa0eaff582,
    parms: &[],
    returns: 0,
    fields: &["use"],
    globals: &["entity_not_per_player", "self"],
    calls: &["target_speed_use"],
    strings: &[],
    run: RuleRun::Acts(|env, _| {
        not_per_player(env, 0);
        env.set_field(env.global(1), 0, env.function(0))?;
        void(env)
    }),
};

/// `void(void) target_give_use`: gives the activator (a player)
/// every item or weapon its target names, those existing only for
/// someone only to them (and to its own one's), and prints the name
/// of a target that is no item.
pub(super) const TARGET_GIVE_USE: Rule = Rule {
    function: "target_give_use",
    cvar: "sv_rust_targets",
    code: 0xe4731df0761c3ba8,
    parms: &[],
    returns: 0,
    fields: &["target", "classname", "targetname", "existsonlyfor", "flags"],
    globals: &["self", "activator"],
    calls: &["find", "item_give_to", "print"],
    strings: &["player", "Target ", " is not item\n"],
    run: RuleRun::Acts(|env, _| {
        let target = env.field(env.global(0), 0)?;
        if env.vm.string(target as i32).is_empty() {
            return void(env);
        }
        if !env.field_is(env.global(1), 1, b"player")? {
            return void(env);
        }
        let targetname = env.field_ofs(2);
        let next = |env: &mut RuleEnv, from: u32| -> anyhow::Result<u32> {
            let target = env.field(env.global(0), 0)?;
            Ok(env.call(0, &[ent(from), [targetname, 0, 0], [target, 0, 0]])?[0])
        };
        let mut e = next(env, 0)?;
        while e != 0 {
            let only = env.field(e, 3)?;
            if only != 0 {
                let mine = env.field(env.global(0), 3)?;
                if (mine != 0 && only != mine) || only != env.global(1) {
                    e = next(env, e)?;
                    continue;
                }
            }
            if bitand(env.field_float(e, 4)?, FLAG_ITEM_OR_WEAPON) == 0.0 {
                let target = env.field(env.global(0), 0)?;
                env.call(2, &[env.string(1), [target, 0, 0], env.string(2)])?;
            } else {
                let a = env.global(1);
                env.call(1, &[ent(e), ent(a)])?;
            }
            e = next(env, e)?;
        }
        void(env)
    }),
};

/// `void(void) spawnfunc_target_give`.
pub(super) const SPAWNFUNC_TARGET_GIVE: Rule = Rule {
    function: "spawnfunc_target_give",
    cvar: "sv_rust_targets",
    code: 0x8d28b18a13b56d52,
    parms: &[],
    returns: 0,
    fields: &["use"],
    globals: &["self"],
    calls: &["target_give_use"],
    strings: &[],
    run: RuleRun::Acts(|env, _| {
        env.set_field(env.global(0), 0, env.function(0))?;
        void(env)
    }),
};

/// `void(void) target_remove_powerups_use`: ends the activator's
/// powerups, and takes its jetpack and fuel unless players start with
/// one.
pub(super) const TARGET_REMOVE_POWERUPS_USE: Rule = Rule {
    function: "target_remove_powerups_use",
    cvar: "sv_rust_targets",
    code: 0x1bc54a70d66a9acf,
    parms: &[],
    returns: 0,
    fields: &["items", "ammo_fuel", "strength_finished", "invincible_finished", "invisibility_finished", "speed_finished"],
    globals: &["player_start_items", "activator"],
    calls: &[],
    strings: &[],
    run: RuleRun::Acts(|env, _| {
        let a = env.global(1);
        if bitand(env.global_float(0), ITEM_JETPACK) == 0.0 {
            env.set_field_float(a, 0, bitand(env.field_float(a, 0)?, NOT_ITEM_JETPACK))?;
            env.set_field_float(a, 1, 0.0)?;
        }
        for k in 2..6 {
            env.set_field_float(a, k, 0.0)?;
        }
        void(env)
    }),
};

/// `void(void) spawnfunc_target_remove_powerups`.
pub(super) const SPAWNFUNC_TARGET_REMOVE_POWERUPS: Rule = Rule {
    function: "spawnfunc_target_remove_powerups",
    cvar: "sv_rust_targets",
    code: 0xd2fc06b8b82c4613,
    parms: &[],
    returns: 0,
    fields: &["use"],
    globals: &["self"],
    calls: &["target_remove_powerups_use"],
    strings: &[],
    run: RuleRun::Acts(|env, _| {
        env.set_field(env.global(0), 0, env.function(0))?;
        void(env)
    }),
};

/// `void(void) target_print_use`: its message in the centre of
/// everyone's screen without an activator or with spawn flag 8, else
/// of the activator's and its spectators'.
pub(super) const TARGET_PRINT_USE: Rule = Rule {
    function: "target_print_use",
    cvar: "sv_rust_targets",
    code: 0xf8088eea18446f53,
    parms: &[],
    returns: 0,
    fields: &["spawnflags", "message"],
    globals: &["activator", "self"],
    calls: &["print_all", "print_to_spec"],
    strings: &[""],
    run: RuleRun::Acts(|env, _| {
        let a = env.global(0);
        let me = env.global(1);
        let message = [env.field(me, 1)?, 0, 0];
        let empty = env.string(0);
        if a == 0 || bitand(env.field_float(me, 0)?, 8) != 0.0 {
            env.call(0, &[arg(PRINT_CENTER), message, empty, empty, empty])?;
        } else {
            env.call(1, &[ent(a), arg(PRINT_CENTER), message, empty, empty, empty])?;
        }
        void(env)
    }),
};

/// `void(void) spawnfunc_target_print`.
pub(super) const SPAWNFUNC_TARGET_PRINT: Rule = Rule {
    function: "spawnfunc_target_print",
    cvar: "sv_rust_targets",
    code: 0x29c16b6812d60b36,
    parms: &[],
    returns: 0,
    fields: &["use"],
    globals: &["self"],
    calls: &["target_print_use"],
    strings: &[],
    run: RuleRun::Acts(|env, _| {
        env.set_field(env.global(0), 0, env.function(0))?;
        void(env)
    }),
};

/// `string(vector p) target_location_nearest`: the name of the
/// nearest location seen from `p` (the nearest one if none is seen),
/// else of the nearest item (heights counting four times), else
/// "somewhere".
pub(super) const TARGET_LOCATION_NEAREST: Rule = Rule {
    function: "target_location_nearest",
    cvar: "sv_rust_targets",
    code: 0x4b4afb7a59709baa,
    parms: &[3],
    returns: 1,
    fields: &["classname", "message", "message2", "netname"],
    globals: &[],
    calls: &["target_location_find_nearest"],
    strings: &["somewhere", "target_location", "###item###"],
    run: RuleRun::Acts(|env, a| {
        let p = a[0];
        let loc = env.call(0, &[p, [env.field_ofs(0), 0, 0], env.string(1), [1.0f32, 1.0, 1.0].map(f32::to_bits)])?[0];
        if loc != 0 {
            return Ok(Some([env.field(loc, 1)?, 0, 0]));
        }
        let loc = env.call(0, &[p, [env.field_ofs(2), 0, 0], env.string(2), [1.0f32, 1.0, 4.0].map(f32::to_bits)])?[0];
        if loc != 0 {
            return Ok(Some([env.field(loc, 3)?, 0, 0]));
        }
        Ok(Some(env.string(0)))
    }),
};

/// `void(void) spawnfunc_target_location`: a named place (its
/// `message`), found by `target_location_nearest`.
pub(super) const SPAWNFUNC_TARGET_LOCATION: Rule = Rule {
    function: "spawnfunc_target_location",
    cvar: "sv_rust_targets",
    code: 0xe41034f755324914,
    parms: &[],
    returns: 0,
    fields: &["classname"],
    globals: &["entity_not_per_player", "self"],
    calls: &[],
    strings: &["target_location"],
    run: RuleRun::Acts(|env, _| {
        not_per_player(env, 0);
        env.set_field(env.global(1), 0, env.string(0)[0])?;
        void(env)
    }),
};
