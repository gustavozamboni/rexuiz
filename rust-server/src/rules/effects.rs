//! Effects sent to every client as temporary entities: a weapon's
//! casings (`server/casing.qc`), gib splashes (`server/violence.qc`),
//! shot impacts (`server/effect_impact.qc`) and curved trails
//! (`server/effect.qc`).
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

/// `effect_impact` (`server/effect_impact.qc`): with an `impacttype`, a
/// shot's impact at `org` sent to everyone (`NET_TE_CSQC_EFFECT_IMPACT`):
/// its type, origin, packed force (`net_compress_vec`) and, in team
/// games, the shooter's (`dmgowner`) team. Switched by `sv_rust_effects`.
pub(super) const EFFECT_IMPACT: Rule = Rule {
    function: "effect_impact",
    cvar: "sv_rust_effects",
    code: 0x0bb54616b8480314,
    parms: &[3, 1, 1, 1, 3, 1, 1],
    returns: 0,
    fields: &["team"],
    globals: &["MSG_BROADCAST", "team_teams"],
    calls: &["vm_WriteByte", "vm_WriteShort", "vm_WriteCoord", "net_compress_vec"],
    strings: &[],
    run: RuleRun::Acts(|env, a| {
        const G_BROADCAST: usize = 0;
        const G_TEAMS: usize = 1;
        const F_BYTE: usize = 0;
        const F_SHORT: usize = 1;
        const F_COORD: usize = 2;
        const F_COMPRESS: usize = 3;
        /// `SVC_TEMPENTITY`, `NET_TE_CSQC_EFFECT_IMPACT`.
        const SVC_TEMPENTITY: f32 = 23.0;
        const TE_EFFECT_IMPACT: f32 = 121.0;
        let (org, force, impacttype, owner) = (a[0], a[4], a[5], a[6][0]);
        if !crate::vm::Vm::truth(impacttype[0]) {
            return Ok(Some([env.vm.globals[0]; 3]));
        }
        let to = [env.global(G_BROADCAST), 0, 0];
        env.call(F_BYTE, &[to, arg(SVC_TEMPENTITY)])?;
        env.call(F_BYTE, &[to, arg(TE_EFFECT_IMPACT)])?;
        env.call(F_SHORT, &[to, [impacttype[0], 0, 0]])?;
        for c in org {
            env.call(F_COORD, &[to, [c, 0, 0]])?;
        }
        let packed = env.call(F_COMPRESS, &[force])?;
        env.call(F_SHORT, &[to, [packed[0], 0, 0]])?;
        let team = if env.global_true(G_TEAMS) { env.field(owner, 0)? } else { 0f32.to_bits() };
        env.call(F_BYTE, &[to, [team, 0, 0]])?;
        Ok(Some([env.vm.globals[0]; 3]))
    }),
};

/// `effect_curveparticles_end` (`server/effect.qc`): the curve message
/// under way, if any, closed by its last speed with bit 0x8000.
/// Switched by `sv_rust_effects`, as the next two.
pub(super) const EFFECT_CURVEPARTICLES_END: Rule = Rule {
    function: "effect_curveparticles_end",
    cvar: "sv_rust_effects",
    code: 0x724dd892de7d890c,
    parms: &[],
    returns: 0,
    fields: &[],
    globals: &["effect_curveparticles_effectno", "effect_curveparticles_spd", "MSG_BROADCAST"],
    calls: &["vm_WriteShort"],
    strings: &[],
    run: RuleRun::Acts(|env, _| {
        const G_EFFECTNO: usize = 0;
        const G_SPD: usize = 1;
        const G_BROADCAST: usize = 2;
        if env.global_true(G_EFFECTNO) {
            let last = bitor(env.global_float(G_SPD), 0x8000);
            env.call(0, &[[env.global(G_BROADCAST), 0, 0], arg(last)])?;
        }
        env.set_global_float(G_EFFECTNO, 0.0);
        Ok(Some([env.vm.globals[0]; 3]))
    }),
};

/// `effect_curveparticles` (`server/effect.qc`): a particle trail along
/// a curve from `start` to `end` (`end_dz` its bow) sent to everyone
/// (`NET_TE_CSQC_ZCURVEPARTICLES`). Trails of the same effect from the
/// same start share one message, each segment after the first led by the
/// previous one's speed (`spd` / 16, 0 to 32767); another effect or
/// start closes it (`effect_curveparticles_end`) and begins a new one.
pub(super) const EFFECT_CURVEPARTICLES: Rule = Rule {
    function: "effect_curveparticles",
    cvar: "sv_rust_effects",
    code: 0xc1d27f9cb9983c1e,
    parms: &[1, 3, 3, 1, 1],
    returns: 0,
    fields: &[],
    globals: &["effect_curveparticles_effectno", "effect_curveparticles_start", "effect_curveparticles_spd", "MSG_BROADCAST"],
    calls: &["effect_curveparticles_end", "vm_WriteByte", "vm_WriteShort", "vm_WriteCoord"],
    strings: &[],
    run: RuleRun::Acts(|env, a| {
        const G_EFFECTNO: usize = 0;
        const G_START: usize = 1;
        const G_SPD: usize = 2;
        const G_BROADCAST: usize = 3;
        const F_END: usize = 0;
        const F_BYTE: usize = 1;
        const F_SHORT: usize = 2;
        const F_COORD: usize = 3;
        /// `SVC_TEMPENTITY`, `NET_TE_CSQC_ZCURVEPARTICLES`.
        const SVC_TEMPENTITY: f32 = 23.0;
        const TE_ZCURVEPARTICLES: f32 = 102.0;
        let effectno = f32::from_bits(a[0][0]);
        let start = a[1].map(f32::from_bits);
        // `spd / 16` is compiled as `* 0.0625`.
        let spd = rexuiz_game::quakec::bound(0.0, (f32::from_bits(a[4][0]) * 0.0625).floor(), 32767.0);
        let to = |env: &RuleEnv| [env.global(G_BROADCAST), 0, 0];
        if effectno != env.global_float(G_EFFECTNO) || start != env.global_vec(G_START) {
            env.call(F_END, &[])?;
            env.call(F_BYTE, &[to(env), arg(SVC_TEMPENTITY)])?;
            env.call(F_BYTE, &[to(env), arg(TE_ZCURVEPARTICLES)])?;
            env.call(F_SHORT, &[to(env), a[0]])?;
            for c in a[1] {
                env.call(F_COORD, &[to(env), [c, 0, 0]])?;
            }
            env.set_global_float(G_EFFECTNO, effectno);
            env.set_global_vec(G_START, start);
        } else {
            env.call(F_SHORT, &[to(env), [env.global(G_SPD), 0, 0]])?;
        }
        for c in a[2] {
            env.call(F_COORD, &[to(env), [c, 0, 0]])?;
        }
        env.call(F_COORD, &[to(env), a[3]])?;
        env.set_global_float(G_SPD, spd);
        Ok(Some([env.vm.globals[0]; 3]))
    }),
};

/// `effect_curveparticles_from_tracetoss` (`server/effect.qc`): a thrown
/// projectile's trail from `start` to `end` at velocity `vel`
/// (`effect_curveparticles`): its bow from the horizontal distance over
/// the horizontal speed (none when the horizontal speed is below a
/// millionth of the vertical one), its speed `vlen(vel)`.
pub(super) const EFFECT_CURVEPARTICLES_FROM_TRACETOSS: Rule = Rule {
    function: "effect_curveparticles_from_tracetoss",
    cvar: "sv_rust_effects",
    code: 0x66341c5add6cf327,
    parms: &[1, 3, 3, 3],
    returns: 0,
    fields: &[],
    globals: &[],
    calls: &["effect_curveparticles"],
    strings: &[],
    run: RuleRun::Acts(|env, a| {
        use rexuiz_game::quakec::vlen;
        let (start, end, vel) = (a[1].map(f32::from_bits), a[2].map(f32::from_bits), a[3].map(f32::from_bits));
        let mut vecxy = sub(end, start);
        vecxy[2] = 0.0;
        let velxy = [vel[0], vel[1], 0.0];
        let end_dz = if vlen(velxy) < 0.000_001 * vel[2].abs() { 0.0 } else { vlen(vecxy) / vlen(velxy) * vel[2] - (end[2] - start[2]) };
        env.call(0, &[a[0], a[1], a[2], arg(end_dz), arg(vlen(vel))])?;
        Ok(Some([env.vm.globals[0]; 3]))
    }),
};

/// `entity(float t) weapon_flash_spawn` (`server/weapon/flash.qc`): a
/// muzzle flash of type `t`, additive, full bright and low precision:
/// the machine gun's (`WEAPON_FLASH_UZI`, flickering through
/// `weapon_flash_uzi_go`), the shotgun's (gone after 0.06 s), the
/// rocket's (fading in 0.1 s); an unknown type is reported and none
/// made. Switched by `sv_rust_effects`, as `weapon_flash`.
pub(super) const WEAPON_FLASH_SPAWN: Rule = Rule {
    function: "weapon_flash_spawn",
    cvar: "sv_rust_effects",
    code: 0x641dd84b519fd31c,
    parms: &[1],
    returns: 1,
    fields: &["think", "nextthink", "frame", "alpha", "effects"],
    globals: &["time"],
    calls: &["spawn", "setmodel", "weapon_flash_uzi_go", "stdproc_remove", "entity_fade_setup", "vm_ftos", "vm_strcat", "backtrace", "remove"],
    strings: &["models/uziflash.md3", "models/flash.md3", "Unknown flash type: ", "\n"],
    run: RuleRun::Acts(|env, a| {
        const THINK: usize = 0;
        const NEXTTHINK: usize = 1;
        const FRAME: usize = 2;
        const ALPHA: usize = 3;
        const EFFECTS: usize = 4;
        const F_SPAWN: usize = 0;
        const F_SETMODEL: usize = 1;
        const F_UZI_GO: usize = 2;
        const F_REMOVE_THINK: usize = 3;
        const F_FADE: usize = 4;
        const F_FTOS: usize = 5;
        const F_STRCAT: usize = 6;
        const F_BACKTRACE: usize = 7;
        const F_REMOVE: usize = 8;
        /// `WEAPON_FLASH_UZI`, `_SHOTGUN`, `_ROCKET`; `VM_EF_ADDITIVE |
        /// VM_EF_FULLBRIGHT | VM_EF_LOWPRECISION`.
        const UZI: f32 = 1.0;
        const SHOTGUN: f32 = 2.0;
        const ROCKET: f32 = 3.0;
        const EFFECTS_FLASH: f32 = 4194848.0;
        let t = f32::from_bits(a[0][0]);
        let flash = env.call(F_SPAWN, &[])?[0];
        let time = |env: &RuleEnv| env.global_float(0);
        if t == UZI {
            env.call(F_SETMODEL, &[ent(flash), env.string(0)])?;
            let go = env.function(F_UZI_GO);
            env.set_field(flash, THINK, go)?;
            env.set_field_float(flash, NEXTTHINK, time(env) + 0.02)?;
            env.set_field_float(flash, FRAME, 2.0)?;
            env.set_field_float(flash, ALPHA, 1.0)?;
            env.set_field_float(flash, EFFECTS, EFFECTS_FLASH)?;
        } else if t == SHOTGUN {
            env.call(F_SETMODEL, &[ent(flash), env.string(0)])?;
            let remove = env.function(F_REMOVE_THINK);
            env.set_field(flash, THINK, remove)?;
            env.set_field_float(flash, NEXTTHINK, time(env) + 0.06)?;
            env.set_field_float(flash, EFFECTS, EFFECTS_FLASH)?;
        } else if t == ROCKET {
            env.call(F_SETMODEL, &[ent(flash), env.string(1)])?;
            env.call(F_FADE, &[ent(flash), arg(time(env)), arg(0.1)])?;
        } else {
            let number = env.call(F_FTOS, &[a[0]])?;
            let text = env.call(F_STRCAT, &[env.string(2), number, env.string(3)])?;
            env.call(F_BACKTRACE, &[text])?;
            env.call(F_REMOVE, &[ent(flash)])?;
            return Ok(Some([0; 3]));
        }
        env.set_field_float(flash, EFFECTS, EFFECTS_FLASH)?;
        Ok(Some([flash, 0, 0]))
    }),
};

/// `weapon_flash(t)` (`server/weapon/flash.qc`): a muzzle flash of type
/// `t` (`weapon_flash_spawn`) put 5 units ahead of the shot origin
/// (`weapon_attach_to_shotorg`).
pub(super) const WEAPON_FLASH: Rule = Rule {
    function: "weapon_flash",
    cvar: "sv_rust_effects",
    code: 0x11bf4ffdd71dca8b,
    parms: &[1],
    returns: 0,
    fields: &[],
    globals: &[],
    calls: &["weapon_flash_spawn", "weapon_attach_to_shotorg"],
    strings: &[],
    run: RuleRun::Acts(|env, a| {
        let flash = env.call(0, &[a[0]])?[0];
        if flash != 0 {
            env.call(1, &[ent(flash), vec3([5.0, 0.0, 0.0])])?;
        }
        Ok(Some([env.vm.globals[0]; 3]))
    }),
};

/// `weapon_flash_uzi_go` (`server/weapon/flash.qc`), the machine gun
/// flash's think every 0.02 s: the next frame but one, a fifth more
/// transparent, removed past frame 10.
pub(super) const WEAPON_FLASH_UZI_GO: Rule = Rule {
    function: "weapon_flash_uzi_go",
    cvar: "sv_rust_effects",
    code: 0x05e2157ac9a14c32,
    parms: &[],
    returns: 0,
    fields: &["frame", "alpha", "nextthink"],
    globals: &["self", "time"],
    calls: &["stdproc_remove"],
    strings: &[],
    run: RuleRun::Acts(|env, _| {
        let me = env.global(0);
        if env.field_float(me, 0)? > 10.0 {
            env.call(0, &[])?;
            return Ok(Some([env.vm.globals[0]; 3]));
        }
        env.set_field_float(me, 0, env.field_float(me, 0)? + 2.0)?;
        env.set_field_float(me, 1, env.field_float(me, 1)? - 0.2)?;
        env.set_field_float(me, 2, env.global_float(1) + 0.02)?;
        Ok(Some([env.vm.globals[0]; 3]))
    }),
};
