//! Effects sent to every client as temporary entities: a weapon's
//! casings (`server/casing.qc`) and gib splashes (`server/violence.qc`).
//! Switched by `sv_rust_effects`; the messages are the QuakeC's, byte for
//! byte.

use super::{arg, ent, vec3};
use crate::vm::{Rule, RuleEnv, RuleRun};
use rexuiz_game::quakec::{add, bitor, scale, sub};

/// `SVC_TEMPENTITY`, `NET_TE_CSQC_CASING`, `NET_TE_CSQC_GIBSPLASH`:
/// folded constants.
const SVC_TEMPENTITY: f32 = 23.0;
const TE_CASING: f32 = 122.0;
const TE_GIBSPLASH: f32 = 123.0;

/// `casing_spawn` (`server/casing.qc`): a casing of type `casingtype`
/// thrown from the gun of `self` (its eye plus the gun's `spawnorigin`
/// along `v_forward`, `v_right` and `v_up`), with velocity `vel`
/// (compressed, `net_compress_vec`) and angles `ang` (each as a byte,
/// 256 per turn); none above `g_casings`. `randomvel`, `avel`,
/// `randomavel` and `casingowner` are unused, as in the QuakeC. Switched
/// by `sv_rust_effects`.
pub(super) const CASING_SPAWN: Rule = Rule {
    function: "casing_spawn",
    cvar: "sv_rust_effects",
    code: 0x45b1014d64d224b1,
    parms: &[3, 1, 3, 3, 1, 1, 1],
    returns: 0,
    fields: &["origin", "view_ofs", "weaponentity", "spawnorigin"],
    globals: &["g_casings", "self", "v_forward", "v_right", "v_up", "MSG_BROADCAST"],
    calls: &["vm_WriteByte", "vm_WriteCoord", "net_compress_vec", "vm_WriteShort"],
    strings: &[],
    run: RuleRun::Acts(casing_spawn),
};

/// `void(vector vel, float randomvel, vector ang, vector avel, float
/// randomavel, float casingtype, entity casingowner)`.
fn casing_spawn(env: &mut RuleEnv, args: &[[u32; 3]]) -> anyhow::Result<Option<[u32; 3]>> {
    const ORIGIN: usize = 0;
    const VIEW_OFS: usize = 1;
    const WEAPONENTITY: usize = 2;
    const SPAWNORIGIN: usize = 3;
    const G_CASINGS: usize = 0;
    const G_SELF: usize = 1;
    const G_FORWARD: usize = 2;
    const G_RIGHT: usize = 3;
    const G_UP: usize = 4;
    const G_BROADCAST: usize = 5;
    const F_BYTE: usize = 0;
    const F_COORD: usize = 1;
    const F_COMPRESS: usize = 2;
    const F_SHORT: usize = 3;
    /// `/ 360`, folded by the compiler into this product.
    const PER_DEGREE: f32 = (1.0f64 / 360.0) as f32;
    let (vel, ang, casingtype) = (args[0], args[2].map(f32::from_bits), f32::from_bits(args[5][0]));
    if casingtype > env.global_float(G_CASINGS) {
        return Ok(Some([env.vm.globals[0]; 3]));
    }
    // `self.weaponentity` read again for each component, as the QuakeC.
    let me = env.global(G_SELF);
    let mut org = add(env.field_vec(me, ORIGIN)?, env.field_vec(me, VIEW_OFS)?);
    let spawn = |env: &RuleEnv, k: u32| -> anyhow::Result<f32> {
        let gun = env.field(env.global(G_SELF), WEAPONENTITY)?;
        Ok(f32::from_bits(env.field_by_ofs(gun, env.field_ofs(SPAWNORIGIN) + k)?.unwrap_or(0)))
    };
    let along = |env: &RuleEnv, g: usize| -> [f32; 3] { env.global_vec(g) };
    org = add(org, scale(along(env, G_FORWARD), spawn(env, 0)?));
    org = sub(org, scale(along(env, G_RIGHT), spawn(env, 1)?));
    org = add(org, scale(along(env, G_UP), spawn(env, 2)?));
    let to = env.global_float(G_BROADCAST);
    for byte in [SVC_TEMPENTITY, TE_CASING, casingtype] {
        env.call(F_BYTE, &[arg(to), arg(byte)])?;
    }
    for c in org {
        env.call(F_COORD, &[arg(to), arg(c)])?;
    }
    let packed = env.call(F_COMPRESS, &[vel])?[0];
    env.call(F_SHORT, &[arg(to), [packed, 0, 0]])?;
    for a in ang {
        env.call(F_BYTE, &[arg(to), arg(a * 256.0 * PER_DEGREE)])?;
    }
    Ok(Some([env.vm.globals[0]; 3]))
}

/// `violence_gib_splash_at` (`server/violence.qc`): gibs of type `type`
/// (with `self`'s species × 8: from 0 to 15) at `org`, flying along
/// `dir` (compressed, `net_compress_vec`); `amount` × 16 of them, from 1
/// to 255; the place in quarters of a unit, rounded down. `gibowner` and
/// `attacker` are unused, as in the QuakeC. Switched by
/// `sv_rust_effects`.
pub(super) const VIOLENCE_GIB_SPLASH_AT: Rule = Rule {
    function: "violence_gib_splash_at",
    cvar: "sv_rust_effects",
    code: 0x04877a7117d00da5,
    parms: &[3, 3, 1, 1, 1, 1],
    returns: 0,
    fields: &["species"],
    globals: &["self", "MSG_BROADCAST"],
    calls: &["vm_WriteByte", "bound", "floor", "vm_WriteShort", "net_compress_vec"],
    strings: &[],
    run: RuleRun::Acts(violence_gib_splash_at),
};

/// `void(vector org, vector dir, float type, float amount, entity
/// gibowner, entity attacker)`.
fn violence_gib_splash_at(env: &mut RuleEnv, args: &[[u32; 3]]) -> anyhow::Result<Option<[u32; 3]>> {
    const SPECIES: usize = 0;
    const G_SELF: usize = 0;
    const G_BROADCAST: usize = 1;
    const F_BYTE: usize = 0;
    const F_BOUND: usize = 1;
    const F_FLOOR: usize = 2;
    const F_SHORT: usize = 3;
    const F_COMPRESS: usize = 4;
    let (org, dir) = (args[0].map(f32::from_bits), args[1]);
    let species = env.field_float(env.global(G_SELF), SPECIES)?;
    let kind = bitor(f32::from_bits(args[2][0]), (8.0 * species) as i32);
    let to = env.global_float(G_BROADCAST);
    for byte in [SVC_TEMPENTITY, TE_GIBSPLASH, kind] {
        env.call(F_BYTE, &[arg(to), arg(byte)])?;
    }
    let amount = env.call(F_BOUND, &[arg(1.0), arg(f32::from_bits(args[3][0]) * 16.0), arg(255.0)])?[0];
    env.call(F_BYTE, &[arg(to), [amount, 0, 0]])?;
    for c in org {
        let q = env.call(F_FLOOR, &[arg(c * 0.25)])?[0];
        env.call(F_SHORT, &[arg(to), [q, 0, 0]])?;
    }
    let packed = env.call(F_COMPRESS, &[dir])?[0];
    env.call(F_SHORT, &[arg(to), [packed, 0, 0]])?;
    Ok(Some([env.vm.globals[0]; 3]))
}

/// `violence_gib_splash` (`server/violence.qc`): gibs from `source`'s
/// eye, flying with its velocity (`violence_gib_splash_at`). Switched by
/// `sv_rust_effects`.
pub(super) const VIOLENCE_GIB_SPLASH: Rule = Rule {
    function: "violence_gib_splash",
    cvar: "sv_rust_effects",
    code: 0xdc0bebb2a1a81e5f,
    parms: &[1, 1, 1, 1],
    returns: 0,
    fields: &["origin", "view_ofs", "velocity"],
    globals: &[],
    calls: &["violence_gib_splash_at"],
    strings: &[],
    run: RuleRun::Acts(violence_gib_splash),
};

/// `void(entity source, float type, float amount, entity attacker)`.
fn violence_gib_splash(env: &mut RuleEnv, args: &[[u32; 3]]) -> anyhow::Result<Option<[u32; 3]>> {
    const ORIGIN: usize = 0;
    const VIEW_OFS: usize = 1;
    const VELOCITY: usize = 2;
    let source = args[0][0];
    let eye = add(env.field_vec(source, ORIGIN)?, env.field_vec(source, VIEW_OFS)?);
    let vel = env.field_vector(source, VELOCITY)?;
    env.call(0, &[vec3(eye), vel, args[1], args[2], ent(source), args[3]])?;
    Ok(Some([env.vm.globals[0]; 3]))
}
