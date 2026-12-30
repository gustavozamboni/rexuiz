//! Spawn points set up at map load (`server/spawn.qc`): `spawn_relocate`,
//! which every `info_player_*` spawn function ends with. Switched by
//! `sv_rust_spawnpoint`.

use super::{arg, ent};
use crate::vm::{Rule, RuleEnv, RuleRun};

fn bits(v: [f32; 3]) -> [u32; 3] {
    v.map(f32::to_bits)
}

/// `spawn_relocate()` (`server/spawn.qc`): a spawn point (`self`) nudged
/// `g_spawn_znudge` up off the floor. When a player's box (`PL_MIN`,
/// `PL_MAX`) starts in a solid there, it is moved out
/// (`entity_move_out_of_solid`, through the world only) and the mapper
/// told by how much in the log; with
/// `g_spawnpoints_auto_move_out_of_solid` it stays there (everyone told
/// once that the map needs fixing), else it is put back, emptied and
/// aborted, as it is when it cannot get out at all. With
/// `g_spawnpoints_autodrop` it drops to the floor. It is used to spawn
/// (`spawnpoint_use`), keeps its team for resets, counts once at least
/// (`cnt`) and marks that the map has team spawns. With `r_showbboxes` a
/// small marker shows where it faces.
pub(super) const SPAWN_RELOCATE: Rule = Rule {
    function: "spawn_relocate",
    cvar: "sv_rust_spawnpoint",
    code: 0x1073ace3dac88e9d,
    parms: &[],
    returns: 0,
    fields: &["origin", "mins", "maxs", "use", "team_saved", "team", "cnt", "angles", "classname", "solid"],
    globals: &["self", "g_spawn_znudge", "PL_MIN", "PL_MAX", "trace_startsolid", "spawn_relocate_claim_once", "spawn_have_team_spawns", "v_forward"],
    calls: &[
        "setorigin", "vm_tracebox", "entity_move_out_of_solid_with_type", "vm_vtos", "print", "vm_ftos", "cvar", "setsize", "entity_droptofloor", "spawnpoint_use", "makevectors", "spawn", "vm_objerror",
    ],
    strings: &[
        "could not get out of solid at all!",
        "^1NOTE: this map needs FIXING. Spawnpoint at ",
        " needs to be moved out of solid, e.g. by '",
        " ",
        "'\n",
        "g_spawnpoints_auto_move_out_of_solid",
        "\u{1}^1NOTE: this map needs FIXING (it contains spawnpoints in solid, see server log)\n",
        "player spawn point in solid, mapper sucks!\n",
        "g_spawnpoints_autodrop",
        "r_showbboxes",
        "info_player_foo",
    ],
    run: RuleRun::Acts(spawn_relocate),
};

/// `void()`.
fn spawn_relocate(env: &mut RuleEnv, _: &[[u32; 3]]) -> anyhow::Result<Option<[u32; 3]>> {
    const ORIGIN: usize = 0;
    const MINS: usize = 1;
    const MAXS: usize = 2;
    const USE: usize = 3;
    const TEAM_SAVED: usize = 4;
    const TEAM: usize = 5;
    const CNT: usize = 6;
    const ANGLES: usize = 7;
    const CLASSNAME: usize = 8;
    const SOLID: usize = 9;
    const G_SELF: usize = 0;
    const G_ZNUDGE: usize = 1;
    const G_PL_MIN: usize = 2;
    const G_PL_MAX: usize = 3;
    const G_STARTSOLID: usize = 4;
    const G_CLAIM_ONCE: usize = 5;
    const G_TEAM_SPAWNS: usize = 6;
    const G_FORWARD: usize = 7;
    const F_SETORIGIN: usize = 0;
    const F_TRACEBOX: usize = 1;
    const F_MOVE_OUT: usize = 2;
    const F_VTOS: usize = 3;
    const F_PRINT: usize = 4;
    const F_FTOS: usize = 5;
    const F_CVAR: usize = 6;
    const F_SETSIZE: usize = 7;
    const F_DROPTOFLOOR: usize = 8;
    const F_SPAWNPOINT_USE: usize = 9;
    const F_MAKEVECTORS: usize = 10;
    const F_SPAWN: usize = 11;
    const F_OBJERROR: usize = 12;
    let me = env.global(G_SELF);
    let cvar = |env: &mut RuleEnv, k: usize| -> anyhow::Result<f32> {
        let name = env.string(k);
        Ok(f32::from_bits(env.call(F_CVAR, &[name])?[0]))
    };
    // `self.origin + '0 0 1' * g_spawn_znudge`.
    let o = env.field_vec(me, ORIGIN)?;
    let z = env.global_float(G_ZNUDGE);
    let nudge = [0.0 * z, 0.0 * z, 1.0 * z];
    env.call(F_SETORIGIN, &[ent(me), bits(std::array::from_fn(|i| o[i] + nudge[i]))])?;
    let me = env.global(G_SELF);
    let origin = env.field_vector(me, ORIGIN)?;
    let (pl_min, pl_max) = (bits(env.global_vec(G_PL_MIN)), bits(env.global_vec(G_PL_MAX)));
    // `TRUE`: no monsters.
    env.call(F_TRACEBOX, &[origin, pl_min, pl_max, origin, arg(1.0), ent(me)])?;
    if env.global_true(G_STARTSOLID) {
        let me = env.global(G_SELF);
        let o = env.field_vec(me, ORIGIN)?;
        env.set_field_vec(me, MINS, env.global_vec(G_PL_MIN))?;
        env.set_field_vec(me, MAXS, env.global_vec(G_PL_MAX))?;
        // `entity_move_out_of_solid(e)`: through the world only
        // (`TRACE_MOVE_WORLDONLY`).
        let out = env.call(F_MOVE_OUT, &[ent(me), arg(3.0)])?;
        if f32::from_bits(out[0]) == 0.0 {
            let text = env.string(0);
            env.call(F_OBJERROR, &[text])?;
            return Ok(Some([env.vm.globals[0]; 3]));
        }
        let below = env.call(F_VTOS, &[bits([o[0] - 0.0, o[1] - 0.0, o[2] - 1.0])])?;
        let head = env.string(1);
        env.call(F_PRINT, &[head, below])?;
        // How far it moved on each axis: the text before each number,
        // and the line's end after the last.
        for (axis, text, tail) in [(0, 2, None), (1, 3, None), (2, 3, Some(4))] {
            let me = env.global(G_SELF);
            let moved = env.field_vec(me, ORIGIN)?[axis] - o[axis];
            let number = env.call(F_FTOS, &[arg(moved)])?;
            let text = env.string(text);
            match tail {
                Some(tail) => {
                    let tail = env.string(tail);
                    env.call(F_PRINT, &[text, number, tail])?;
                }
                None => {
                    env.call(F_PRINT, &[text, number])?;
                }
            }
        }
        if cvar(env, 5)? != 0.0 {
            if !env.global_true(G_CLAIM_ONCE) {
                let text = env.string(6);
                env.call(F_PRINT, &[text])?;
                env.set_global_float(G_CLAIM_ONCE, 1.0);
            }
        } else {
            let me = env.global(G_SELF);
            env.call(F_SETORIGIN, &[ent(me), bits(o)])?;
            let me = env.global(G_SELF);
            env.set_field_vec(me, MAXS, [0.0; 3])?;
            env.set_field_vec(me, MINS, [0.0; 3])?;
            let text = env.string(7);
            env.call(F_OBJERROR, &[text])?;
            return Ok(Some([env.vm.globals[0]; 3]));
        }
    }
    if cvar(env, 8)? != 0.0 {
        let me = env.global(G_SELF);
        let (pl_min, pl_max) = (bits(env.global_vec(G_PL_MIN)), bits(env.global_vec(G_PL_MAX)));
        env.call(F_SETSIZE, &[ent(me), pl_min, pl_max])?;
        env.call(F_DROPTOFLOOR, &[])?;
    }
    let me = env.global(G_SELF);
    env.set_field(me, USE, env.function(F_SPAWNPOINT_USE))?;
    let team = env.field(me, TEAM)?;
    env.set_field(me, TEAM_SAVED, team)?;
    if env.field_float(me, CNT)? == 0.0 {
        env.set_field_float(me, CNT, 1.0)?;
    }
    if env.field_float(me, TEAM)? != 0.0 {
        env.set_global_float(G_TEAM_SPAWNS, 1.0);
    }
    if cvar(env, 9)? != 0.0 {
        let me = env.global(G_SELF);
        let angles = env.field_vector(me, ANGLES)?;
        env.call(F_MAKEVECTORS, &[angles])?;
        let e = env.call(F_SPAWN, &[])?[0];
        env.set_field(e, CLASSNAME, env.string(10)[0])?;
        let me = env.global(G_SELF);
        let (o, forward) = (env.field_vec(me, ORIGIN)?, env.global_vec(G_FORWARD));
        env.call(F_SETORIGIN, &[ent(e), bits(std::array::from_fn(|i| o[i] + forward[i] * 24.0))])?;
        env.call(F_SETSIZE, &[ent(e), bits([-8.0; 3]), bits([8.0; 3])])?;
        // `VM_SOLID_TRIGGER`.
        env.set_field_float(e, SOLID, 1.0)?;
    }
    Ok(Some([env.vm.globals[0]; 3]))
}
