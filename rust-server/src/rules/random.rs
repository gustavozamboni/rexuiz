//! Random helpers (`server/random.qc`): numbers in [-1, 1), spreads,
//! points in a box, the clients' shared random seed and the shuffled
//! queue. Each draws from the engine's `random()` as the QuakeC does,
//! in the same order, so both keep the same sequence. Switched by
//! `sv_rust_random`.

use super::{arg, ent};
use crate::vm::{Rule, RuleEnv, RuleRun, Vm};
use rexuiz_game::quakec::{bitor, bound, max};

const CALLS: &[&str] = &["random", "random_2", "spawn", "net_link_entity", "RandomSeed_Think", "RandomSeed_Send", "random_queue_end", "random_queue_next", "stdproc_remove"];
const F_RANDOM: usize = 0;
const F_RANDOM_2: usize = 1;
const F_SPAWN: usize = 2;
const F_LINK: usize = 3;
const F_SEED_THINK: usize = 4;
const F_SEED_SEND: usize = 5;
const F_QUEUE_END: usize = 6;
const F_QUEUE_NEXT: usize = 7;
const F_REMOVE: usize = 8;

const FIELDS: &[&str] = &["cnt", "nextthink", "SendFlags", "think", "owner", "enemy", "health", "message"];
const CNT: usize = 0;
const NEXTTHINK: usize = 1;
const SENDFLAGS: usize = 2;
const THINK: usize = 3;
const OWNER: usize = 4;
const ENEMY: usize = 5;
const HEALTH: usize = 6;
const MESSAGE: usize = 7;

const GLOBALS: &[&str] = &["self", "time", "randomseed", "random_queue", "random_queue_iterator", "random_queue_depth"];
const G_SELF: usize = 0;
const G_TIME: usize = 1;
const G_SEED: usize = 2;
const G_QUEUE: usize = 3;
const G_ITERATOR: usize = 4;
const G_DEPTH: usize = 5;

fn random(env: &mut RuleEnv) -> anyhow::Result<f32> {
    Ok(f32::from_bits(env.call(F_RANDOM, &[])?[0]))
}

fn random_2_of(env: &mut RuleEnv) -> anyhow::Result<f32> {
    Ok(f32::from_bits(env.call(F_RANDOM_2, &[])?[0]))
}

fn done(env: &RuleEnv) -> anyhow::Result<Option<[u32; 3]>> {
    Ok(Some([env.vm.globals[0]; 3]))
}

macro_rules! random_rule {
    ($rule:ident, $name:literal, $code:literal, $parms:expr, $returns:literal, $run:ident) => {
        pub(super) const $rule: Rule = Rule {
            function: $name,
            cvar: "sv_rust_random",
            code: $code,
            parms: $parms,
            returns: $returns,
            fields: FIELDS,
            globals: GLOBALS,
            calls: CALLS,
            strings: &[],
            run: RuleRun::Acts($run),
        };
    };
}

random_rule!(RANDOM_2, "random_2", 0x2d8a5d6c1c96bf37, &[], 1, random_2);
/// `random_2()`: `random() * 2 - 1`, in [-1, 1).
fn random_2(env: &mut RuleEnv, _: &[[u32; 3]]) -> anyhow::Result<Option<[u32; 3]>> {
    let r = random(env)?;
    Ok(Some(arg(r * 2.0 - 1.0)))
}

random_rule!(RANDOM_SPREAD_VECTOR, "random_spread_vector", 0x813f6e1804680607, &[1, 1, 1, 1], 3, spread_vector);
/// `random_spread_vector(side, up, up_min, up_min_rand)`: x and y within
/// ±`side` (two `random_2` each, times 2), z the larger of `up *
/// random()` and `up_min` plus ±`up_min_rand` times 2.
fn spread_vector(env: &mut RuleEnv, a: &[[u32; 3]]) -> anyhow::Result<Option<[u32; 3]>> {
    let [side, up, up_min, up_min_rand] = [0, 1, 2, 3].map(|k| f32::from_bits(a[k][0]));
    let x = random_2_of(env)? * 2.0 * side;
    let y = random_2_of(env)? * 2.0 * side;
    let high = up * random(env)?;
    let low = up_min + up_min_rand * random_2_of(env)? * 2.0;
    Ok(Some([x, y, max(&[high, low])].map(f32::to_bits)))
}

random_rule!(RANDOM_POS, "random_pos", 0x83bd67d011be9f20, &[3, 3], 3, random_pos);
/// `random_pos(m1, m2)`: a point in the box from `m1` to `m2`, a draw
/// per axis (x, y, z).
fn random_pos(env: &mut RuleEnv, a: &[[u32; 3]]) -> anyhow::Result<Option<[u32; 3]>> {
    let (m1, m2) = (a[0].map(f32::from_bits), a[1].map(f32::from_bits));
    let size: [f32; 3] = std::array::from_fn(|i| m2[i] - m1[i]);
    let mut v = [0.0f32; 3];
    for i in 0..3 {
        v[i] = size[i] * random(env)? + m1[i];
    }
    Ok(Some(v.map(f32::to_bits)))
}

random_rule!(RANDOM_SEED_THINK, "RandomSeed_Think", 0xe1b734c6f503c368, &[], 0, seed_think);
/// `RandomSeed_Think()`, every 5 seconds: a new seed for the clients'
/// effects (0 to 65535), sent.
fn seed_think(env: &mut RuleEnv, _: &[[u32; 3]]) -> anyhow::Result<Option<[u32; 3]>> {
    let r = random(env)?;
    let me = env.global(G_SELF);
    env.set_field_float(me, CNT, bound(0.0, (r * 65536.0).floor(), 65535.0))?;
    let at = env.global_float(G_TIME) + 5.0;
    env.set_field_float(me, NEXTTHINK, at)?;
    let f = bitor(env.field_float(me, SENDFLAGS)?, 1);
    env.set_field_float(me, SENDFLAGS, f)?;
    done(env)
}

random_rule!(RANDOM_SEED_SPAWN, "random_seed_spawn", 0x49d72299f9ad1127, &[], 0, seed_spawn);
/// `random_seed_spawn()`, at map start: the seed's entity, networked,
/// its first seed drawn at once (its `think` as itself).
fn seed_spawn(env: &mut RuleEnv, _: &[[u32; 3]]) -> anyhow::Result<Option<[u32; 3]>> {
    let seed = env.call(F_SPAWN, &[])?[0];
    env.set_global(G_SEED, seed);
    let think = env.function(F_SEED_THINK);
    env.set_field(seed, THINK, think)?;
    let send = env.function(F_SEED_SEND);
    env.call(F_LINK, &[ent(seed), arg(0.0), arg(0.0), [send, 0, 0]])?;
    let old = env.global(G_SELF);
    let seed = env.global(G_SEED);
    env.set_global(G_SELF, seed);
    let think = env.field(seed, THINK)?;
    env.call_function(think as usize, &[])?;
    env.set_global(G_SELF, old);
    done(env)
}

random_rule!(RANDOM_QUEUE_END, "random_queue_end", 0x9beeb038ba994605, &[], 0, queue_end);
/// `random_queue_end()`: the queue's entries removed next frame, the
/// queue emptied.
fn queue_end(env: &mut RuleEnv, _: &[[u32; 3]]) -> anyhow::Result<Option<[u32; 3]>> {
    let mut e = env.global(G_QUEUE);
    while Vm::truth(e) {
        let remove = env.function(F_REMOVE);
        env.set_field(e, THINK, remove)?;
        let now = env.global_float(G_TIME);
        env.set_field_float(e, NEXTTHINK, now)?;
        e = env.field(e, OWNER)?;
    }
    env.set_global(G_QUEUE, 0);
    env.set_global(G_ITERATOR, 0);
    env.set_global_float(G_DEPTH, 0.0);
    done(env)
}

random_rule!(RANDOM_QUEUE_START, "random_queue_start", 0xaca362007832e829, &[], 0, queue_start);
/// `random_queue_start()`: a new queue (the last one ended).
fn queue_start(env: &mut RuleEnv, _: &[[u32; 3]]) -> anyhow::Result<Option<[u32; 3]>> {
    env.call(F_QUEUE_END, &[])?;
    done(env)
}

random_rule!(RANDOM_QUEUE_PUSH, "random_queue_push", 0x3e3645a31cca1610, &[1, 1, 1], 0, queue_push);
/// `random_queue_push(e, f, s)`: an entry (`enemy`, `health`, `message`)
/// put at a random place among the entries so far (its depth times a
/// draw, floored, from the head).
fn queue_push(env: &mut RuleEnv, a: &[[u32; 3]]) -> anyhow::Result<Option<[u32; 3]>> {
    let mut after = 0;
    let mut before = env.global(G_QUEUE);
    let depth = env.global_float(G_DEPTH) + 1.0;
    env.set_global_float(G_DEPTH, depth);
    let n = (depth * random(env)?).floor();
    let mut i = 0.0f32;
    while i < n {
        after = before;
        before = env.field(before, OWNER)?;
        i += 1.0;
    }
    let insert = env.call(F_SPAWN, &[])?[0];
    env.set_field(insert, OWNER, before)?;
    env.set_field(insert, ENEMY, a[0][0])?;
    env.set_field(insert, HEALTH, a[1][0])?;
    env.set_field(insert, MESSAGE, a[2][0])?;
    if Vm::truth(after) {
        env.set_field(after, OWNER, insert)?;
    } else {
        env.set_global(G_QUEUE, insert);
    }
    done(env)
}

random_rule!(RANDOM_QUEUE_NEXT, "random_queue_next", 0xceef9a74acc7500d, &[], 1, queue_next);
/// `random_queue_next()`: the iterator on the next entry (the first at
/// the start); whether there is one.
fn queue_next(env: &mut RuleEnv, _: &[[u32; 3]]) -> anyhow::Result<Option<[u32; 3]>> {
    let it = env.global(G_ITERATOR);
    let next = if Vm::truth(it) { env.field(it, OWNER)? } else { env.global(G_QUEUE) };
    env.set_global(G_ITERATOR, next);
    Ok(Some(arg(if next != 0 { 1.0 } else { 0.0 })))
}

random_rule!(RANDOM_QUEUE_NEXT_CIRCLE, "random_queue_next_circle", 0xb66928cceec33f9a, &[], 1, queue_next_circle);
/// `random_queue_next_circle()`: the next entry, from the first again
/// after the last.
fn queue_next_circle(env: &mut RuleEnv, _: &[[u32; 3]]) -> anyhow::Result<Option<[u32; 3]>> {
    if !Vm::truth(env.call(F_QUEUE_NEXT, &[])?[0]) {
        return Ok(Some(env.call(F_QUEUE_NEXT, &[])?));
    }
    Ok(Some(arg(1.0)))
}

random_rule!(RANDOM_QUEUE_ENT, "random_queue_ent", 0x086c27f3dc69d9d2, &[], 1, queue_ent);
/// `random_queue_ent()`: the current entry's entity.
fn queue_ent(env: &mut RuleEnv, _: &[[u32; 3]]) -> anyhow::Result<Option<[u32; 3]>> {
    let it = env.global(G_ITERATOR);
    Ok(Some([env.field(it, ENEMY)?, 0, 0]))
}

random_rule!(RANDOM_QUEUE_FLOAT, "random_queue_float", 0x503e75f594370e89, &[], 1, queue_float);
/// `random_queue_float()`: the current entry's number.
fn queue_float(env: &mut RuleEnv, _: &[[u32; 3]]) -> anyhow::Result<Option<[u32; 3]>> {
    let it = env.global(G_ITERATOR);
    Ok(Some([env.field(it, HEALTH)?, 0, 0]))
}
