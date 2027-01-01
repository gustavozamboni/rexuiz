//! RocketMinsta's heal effects (`server/rm.qc`): the particles seen where
//! a player is healed and the Medic's emitter following its patient,
//! switched by `sv_rust_heal_effects`; and its random bit picks
//! (`rm_randombit`, `rm_randombits`), switched by `sv_rust_random_bits`.

use super::common::next_real_client;
use super::{arg, ent, float, qdiv, vec3};
use crate::vm::{Rule, RuleEnv, RuleRun, Vm};
use rexuiz_game::quakec::{add, bitand, bitor, scale};

/// `RM_BUFFS_MEDIC`.
const MEDIC: i32 = 16;

fn done(env: &RuleEnv) -> anyhow::Result<Option<[u32; 3]>> {
    Ok(Some([env.vm.globals[0]; 3]))
}

fn truth_f(x: f32) -> bool {
    Vm::truth(x.to_bits())
}

/// `ENTITY_CENTER(e)`: its origin plus the middle of its box.
fn center(env: &RuleEnv, e: u32, (origin, mins, maxs): (usize, usize, usize)) -> anyhow::Result<[f32; 3]> {
    let mid = scale(add(env.field_vec(e, mins)?, env.field_vec(e, maxs)?), 0.5);
    Ok(add(env.field_vec(e, origin)?, mid))
}

/// `RM_BUFFS_PRESENT(e, RM_BUFFS_MEDIC)`: Medic among its buffs in effect.
fn medic(env: &RuleEnv, e: u32, effective: usize) -> anyhow::Result<bool> {
    Ok(bitand(env.field_float(e, effective)?, MEDIC) == MEDIC as f32)
}

/// `float(entity to, float sf) rm_effect_heal_emitter_send`: the
/// emitter's place, its coordinates as 24-bit integers
/// (`NET_CSQC_RM_EFFECT_HEAL_EMITTER`). Returns `TRUE`.
pub(super) const RM_EFFECT_HEAL_EMITTER_SEND: Rule = Rule {
    function: "rm_effect_heal_emitter_send",
    cvar: "sv_rust_heal_effects",
    code: 0xb02f1841a6006fc9,
    parms: &[1, 1],
    returns: 1,
    fields: &["origin"],
    globals: &["self"],
    calls: &["vm_WriteByte", "net_write_int24"],
    strings: &[],
    run: RuleRun::Acts(|env, _| {
        /// `MSG_ENTITY`, `NET_CSQC_RM_EFFECT_HEAL_EMITTER`.
        const MSG_ENTITY: f32 = 5.0;
        const NET_CSQC_RM_EFFECT_HEAL_EMITTER: f32 = 50.0;
        env.call(0, &[arg(MSG_ENTITY), arg(NET_CSQC_RM_EFFECT_HEAL_EMITTER)])?;
        for k in 0..3 {
            let v = env.field_vec(env.global(0), 0)?[k];
            env.call(1, &[arg(MSG_ENTITY), arg(v)])?;
        }
        Ok(float(1.0))
    }),
};

/// `float(void) rm_effect_heal_emitter_customize`: the emitter (`self`)
/// is seen by the Medic who owns it and, in team games, its team mates.
pub(super) const RM_EFFECT_HEAL_EMITTER_CUSTOMIZE: Rule = Rule {
    function: "rm_effect_heal_emitter_customize",
    cvar: "sv_rust_heal_effects",
    code: 0x6946b81059cec863,
    parms: &[],
    returns: 1,
    fields: &["owner", "team"],
    globals: &["self", "other", "team_teams"],
    calls: &[],
    strings: &[],
    run: RuleRun::Acts(|env, _| {
        let (me, other) = (env.global(0), env.global(1));
        let owner = env.field(me, 0)?;
        let seen = other == owner || (truth_f(env.global_float(2)) && env.field_float(other, 1)? == env.field_float(owner, 1)?);
        Ok(float(if seen { 1.0 } else { 0.0 }))
    }),
};

/// `void(void) rm_effect_heal_emitter_think`, each frame: the emitter
/// (`self`) goes when its patient (`enemy`) is gone or has another, or
/// its owner lost Medic; otherwise it follows the patient's centre, sent
/// again when it moved.
pub(super) const RM_EFFECT_HEAL_EMITTER_THINK: Rule = Rule {
    function: "rm_effect_heal_emitter_think",
    cvar: "sv_rust_heal_effects",
    code: 0xe3e42228f7a98628,
    parms: &[],
    returns: 0,
    fields: &["enemy", "heal_emitter", "owner", "effective_buffs", "nextthink", "oldorigin", "origin", "mins", "maxs", "SendFlags"],
    globals: &["self", "time"],
    calls: &["wasfreed", "remove", "setorigin"],
    strings: &[],
    run: RuleRun::Acts(|env, _| {
        const ENEMY: usize = 0;
        const HEAL_EMITTER: usize = 1;
        const OWNER: usize = 2;
        const EFFECTIVE: usize = 3;
        const NEXTTHINK: usize = 4;
        const OLDORIGIN: usize = 5;
        const ORIGIN: usize = 6;
        const MINS: usize = 7;
        const MAXS: usize = 8;
        const SEND_FLAGS: usize = 9;
        let me = env.global(0);
        let enemy = env.field(me, ENEMY)?;
        let gone = Vm::truth(env.call(0, &[ent(enemy)])?[0])
            || env.field(env.field(me, ENEMY)?, HEAL_EMITTER)? != me
            || !medic(env, env.field(me, OWNER)?, EFFECTIVE)?;
        if gone {
            env.call(1, &[ent(me)])?;
            return done(env);
        }
        env.set_field_float(me, NEXTTHINK, env.global_float(1))?;
        env.set_field_vec(me, OLDORIGIN, env.field_vec(me, ORIGIN)?)?;
        let to = center(env, env.field(me, ENEMY)?, (ORIGIN, MINS, MAXS))?;
        env.call(2, &[ent(me), vec3(to)])?;
        let me = env.global(0);
        if env.field_vec(me, ORIGIN)? != env.field_vec(me, OLDORIGIN)? {
            env.set_field_float(me, SEND_FLAGS, bitor(env.field_float(me, SEND_FLAGS)?, 1))?;
        }
        done(env)
    }),
};

/// `void(entity e, entity own) rm_effect_heal_emitter`: a Medic's (`own`)
/// emitter on its patient `e` (its `heal_emitter`), at its centre,
/// thinking each frame and networked to all.
///
/// Compatibility: the QuakeC copies `self`'s origin to `self.oldorigin`
/// (not the emitter's), kept here.
pub(super) const RM_EFFECT_HEAL_EMITTER: Rule = Rule {
    function: "rm_effect_heal_emitter",
    cvar: "sv_rust_heal_effects",
    code: 0xa3254de032c32f57,
    parms: &[1, 1],
    returns: 0,
    fields: &["effective_buffs", "owner", "enemy", "heal_emitter", "origin", "mins", "maxs", "oldorigin", "think", "nextthink"],
    globals: &["self", "time"],
    calls: &["spawn", "setorigin", "rm_effect_heal_emitter_think", "rm_effect_heal_emitter_send", "net_link_entity"],
    strings: &[],
    run: RuleRun::Acts(|env, args| {
        const EFFECTIVE: usize = 0;
        const OWNER: usize = 1;
        const ENEMY: usize = 2;
        const HEAL_EMITTER: usize = 3;
        const ORIGIN: usize = 4;
        const MINS: usize = 5;
        const MAXS: usize = 6;
        const OLDORIGIN: usize = 7;
        const THINK: usize = 8;
        const NEXTTHINK: usize = 9;
        let (e, own) = (args[0][0], args[1][0]);
        if !medic(env, own, EFFECTIVE)? {
            return done(env);
        }
        let emitter = env.call(0, &[])?[0];
        env.set_field(emitter, OWNER, own)?;
        env.set_field(emitter, ENEMY, e)?;
        env.set_field(e, HEAL_EMITTER, emitter)?;
        let at = center(env, e, (ORIGIN, MINS, MAXS))?;
        env.call(1, &[ent(emitter), vec3(at)])?;
        let me = env.global(0);
        env.set_field_vec(me, OLDORIGIN, env.field_vec(me, ORIGIN)?)?;
        env.set_field(emitter, THINK, env.function(2))?;
        env.set_field_float(emitter, NEXTTHINK, env.global_float(1))?;
        env.call(4, &[ent(emitter), arg(0.0), arg(0.0), [env.function(3), 0, 0]])?;
        done(env)
    }),
};

/// `void(entity e) rm_effect_heal`: heal particles at `e`'s eye for each
/// real client but `e` and its spectators (whose `enemy` it is); an enemy
/// player does not see a stealthy one (`hg_stealth`) or one it sees
/// fainter than 0.15 (`player_alpha`).
pub(super) const RM_EFFECT_HEAL: Rule = Rule {
    function: "rm_effect_heal",
    cvar: "sv_rust_heal_effects",
    code: 0x79c9db54ba070bb5,
    parms: &[1],
    returns: 0,
    fields: &["flags", "origin", "view_ofs", "enemy", "classname", "hg_stealth"],
    globals: &["client_max_count", "msg_entity"],
    calls: &["nextent", "vm_num_for_edict", "clienttype", "team_is_different_teams", "player_alpha", "vm_WriteByte", "vm_WriteCoord"],
    strings: &[],
    run: RuleRun::Acts(|env, args| {
        const ORIGIN: usize = 1;
        const VIEW_OFS: usize = 2;
        const ENEMY: usize = 3;
        const CLASSNAME: usize = 4;
        const STEALTH: usize = 5;
        const G_MSG_ENTITY: usize = 1;
        /// `MSG_ONE`, `SVC_TEMPENTITY`, `NET_TE_CSQC_RM_EFFECT_HEAL`.
        const MSG_ONE: f32 = 1.0;
        const SVC_TEMPENTITY: f32 = 23.0;
        const TE_EFFECT_HEAL: f32 = 131.0;
        /// Below this alpha (`player_alpha`), an enemy is not seen.
        const UNSEEN_ALPHA: f32 = 0.15;
        let e = args[0][0];
        let o = add(env.field_vec(e, ORIGIN)?, env.field_vec(e, VIEW_OFS)?);
        let mut c = 0;
        loop {
            c = next_real_client(env, c, 0, (0, 1, 2), 0)?;
            if c == 0 {
                return done(env);
            }
            if c == e || env.field(c, ENEMY)? == e {
                continue;
            }
            if env.field_is(c, CLASSNAME, b"player")?
                && Vm::truth(env.call(3, &[ent(c), ent(e)])?[0])
                && (env.field_true(e, STEALTH)? || f32::from_bits(env.call(4, &[ent(e), ent(c)])?[0]) < UNSEEN_ALPHA)
            {
                continue;
            }
            env.set_global(G_MSG_ENTITY, c);
            env.call(5, &[arg(MSG_ONE), arg(SVC_TEMPENTITY)])?;
            env.call(5, &[arg(MSG_ONE), arg(TE_EFFECT_HEAL)])?;
            for v in o {
                env.call(6, &[arg(MSG_ONE), arg(v)])?;
            }
        }
    }),
};

/// `float(float bits) rm_randombit`: one of the bits set in `bits`, each
/// as likely (a reservoir pick on `random()`); `bits` itself when it has
/// at most one.
pub(super) const RM_RANDOMBIT: Rule = Rule {
    function: "rm_randombit",
    cvar: "sv_rust_random_bits",
    code: 0x27cf364521030bd8,
    parms: &[1],
    returns: 1,
    fields: &[],
    globals: &[],
    calls: &["random"],
    strings: &[],
    run: RuleRun::Acts(|env, args| {
        let bits = f32::from_bits(args[0][0]);
        if !truth_f(bitand(bits, (bits - 1.0) as i32)) {
            return Ok(float(bits));
        }
        let mut r = f32::from_bits(env.call(0, &[])?[0]);
        let (mut b, mut n, mut f) = (0.0f32, 0.0f32, 1.0f32);
        while f <= bits {
            if truth_f(bitand(bits, f as i32)) {
                n += 1.0;
                r *= n;
                if r <= 1.0 {
                    b = f;
                } else {
                    r = qdiv(r - 1.0, n - 1.0);
                }
            }
            f *= 2.0;
        }
        Ok(float(b))
    }),
};

/// `float(float bits, float k, float error_return) rm_randombits`: up to
/// `k` different bits of `bits` at random (`rm_randombit`); with
/// `error_return`, -1 when `bits` ran out before `k` were picked.
pub(super) const RM_RANDOMBITS: Rule = Rule {
    function: "rm_randombits",
    cvar: "sv_rust_random_bits",
    code: 0xbac1fc6ccfc46e18,
    parms: &[1, 1, 1],
    returns: 1,
    fields: &[],
    globals: &[],
    calls: &["rm_randombit"],
    strings: &[],
    run: RuleRun::Acts(|env, args| {
        let bits = f32::from_bits(args[0][0]);
        let mut k = f32::from_bits(args[1][0]);
        let mut r = 0.0f32;
        while k > 0.0 && bits != r {
            r += f32::from_bits(env.call(0, &[arg(bits - r)])?[0]);
            k -= 1.0;
        }
        if truth_f(f32::from_bits(args[2][0])) && k > 0.0 {
            return Ok(float(-1.0));
        }
        Ok(float(r))
    }),
};
