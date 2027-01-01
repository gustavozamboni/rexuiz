//! The map's logic triggers of `server/trigger.qc`: multiple (and once)
//! triggers firing, waiting and reset, relays and delays, counters,
//! healing brushes, flip-flops, mono-flops and multivibrators. Behind
//! `sv_rust_trigger_logic`.
//!
//! Compatibility kept from the QuakeC as compiled:
//! - `!x` on a float is `x == 0` (`-0` too), `if (x)` its truth
//!   ([`Vm::truth`]); `a && b` short-circuits;
//! - the multivibrator's cycle start is
//!   `floor((time + phase) / (wait + respawntime)) * (wait + respawntime) - phase`,
//!   left to right, and its next think adds `0.01` last.

use super::{arg, ent, qdiv};
use crate::vm::{Rule, RuleEnv, RuleRun, Vm};
use rexuiz_game::quakec::bitand;

/// A void function's result: the return slot left as it is.
fn void(env: &RuleEnv) -> anyhow::Result<Option<[u32; 3]>> {
    Ok(Some([env.vm.globals[0]; 3]))
}

/// A float as stored by QuakeC's `!` and comparisons: 1 or 0.
fn flag(b: bool) -> f32 {
    if b { 1.0 } else { 0.0 }
}

/// `VM_SOLID_BBOX`.
const SOLID_BBOX: f32 = 2.0;
/// `CHAN_AUTO`, `VOL_BASE`, `ATTN_NORM`.
const CHAN_AUTO: f32 = 0.0;
const VOL_BASE: f32 = f32::from_bits(0x3f33_3333);
const ATTN_NORM: f32 = 0.5;
/// `PRINT_CENTER`: a value of the `PRINT_` enum.
const PRINT_CENTER: f32 = 0.0;
/// `0.01` as compiled.
const HUNDREDTH: f32 = f32::from_bits(0x3c23_d70a);

/// `void(void) trigger_multiple_wait`: the wait over, a trigger that is
/// shot (`max_health`) gets its health back and can be shot again.
pub(super) const TRIGGER_MULTIPLE_WAIT: Rule = Rule {
    function: "trigger_multiple_wait",
    cvar: "sv_rust_trigger_logic",
    code: 0xe414d00993d9198e,
    parms: &[],
    returns: 0,
    fields: &["max_health", "health", "takedamage", "solid"],
    globals: &["self", "DAMAGE_YES"],
    calls: &[],
    strings: &[],
    run: RuleRun::Acts(|env, _| {
        let me = env.global(0);
        rearm(env, me, [0, 1, 2, 3], 1)?;
        void(env)
    }),
};

/// A shot trigger's health back (`max_health`), taking damage
/// (`DAMAGE_YES`, global `damage_yes`) and solid again; nothing without
/// `max_health`. `fields`: `max_health`, `health`, `takedamage`, `solid`.
fn rearm(env: &mut RuleEnv, me: u32, fields: [usize; 4], damage_yes: usize) -> anyhow::Result<()> {
    let [max_health, health, takedamage, solid] = fields;
    if env.field_true(me, max_health)? {
        env.set_field(me, health, env.field(me, max_health)?)?;
        env.set_field(me, takedamage, env.global(damage_yes))?;
        env.set_field_float(me, solid, SOLID_BBOX)?;
    }
    Ok(())
}

/// `void(void) trigger_multiple_fire`: unless already fired (a think to
/// come), the trigger's sound at its `enemy`, no more damage, its
/// targets used by its `enemy` (`activator`) and `goalentity`
/// (`other`); then it waits `wait` seconds, or, without a wait and not
/// a `trigger_multiple`, is touched and used no more.
pub(super) const TRIGGER_MULTIPLE_FIRE: Rule = Rule {
    function: "trigger_multiple_fire",
    cvar: "sv_rust_trigger_logic",
    code: 0x9d658fa240456f27,
    parms: &[],
    returns: 0,
    fields: &["nextthink", "noise", "enemy", "takedamage", "goalentity", "wait", "think", "classname", "touch", "use"],
    globals: &["self", "time", "DAMAGE_NO", "activator", "other"],
    calls: &["vm_sound", "trigger_use_targets", "trigger_multiple_wait", "stdproc_nothing"],
    strings: &["trigger_multiple"],
    run: RuleRun::Acts(|env, _| {
        const NEXTTHINK: usize = 0;
        const NOISE: usize = 1;
        const ENEMY: usize = 2;
        const TAKEDAMAGE: usize = 3;
        const GOALENTITY: usize = 4;
        const WAIT: usize = 5;
        const THINK: usize = 6;
        const CLASSNAME: usize = 7;
        const TOUCH: usize = 8;
        const USE: usize = 9;
        let me = env.global(0);
        if env.field_float(me, NEXTTHINK)? > env.global_float(1) {
            return void(env);
        }
        let noise = env.field(me, NOISE)?;
        if !env.vm.string(noise as i32).is_empty() {
            let enemy = env.field(me, ENEMY)?;
            env.call(0, &[ent(enemy), arg(CHAN_AUTO), [noise, 0, 0], arg(VOL_BASE), arg(ATTN_NORM)])?;
        }
        let me = env.global(0);
        env.set_field(me, TAKEDAMAGE, env.global(2))?;
        env.set_global(3, env.field(me, ENEMY)?);
        env.set_global(4, env.field(me, GOALENTITY)?);
        env.call(1, &[])?;
        let me = env.global(0);
        if env.field_float(me, WAIT)? > 0.0 {
            env.set_field(me, THINK, env.function(2))?;
            env.set_field_float(me, NEXTTHINK, env.global_float(1) + env.field_float(me, WAIT)?)?;
        } else if !env.field_is(me, CLASSNAME, b"trigger_multiple")? {
            env.set_field(me, TOUCH, env.function(3))?;
            env.set_field(me, USE, env.function(3))?;
        }
        void(env)
    }),
};

/// `void(void) trigger_multiple_use`: used, the trigger fires
/// ([`TRIGGER_MULTIPLE_FIRE`]) for `activator`, through `other`.
pub(super) const TRIGGER_MULTIPLE_USE: Rule = Rule {
    function: "trigger_multiple_use",
    cvar: "sv_rust_trigger_logic",
    code: 0xea58c9936c7092fb,
    parms: &[],
    returns: 0,
    fields: &["goalentity", "enemy"],
    globals: &["self", "other", "activator"],
    calls: &["trigger_multiple_fire"],
    strings: &[],
    run: RuleRun::Acts(|env, _| {
        let me = env.global(0);
        env.set_field(me, 0, env.global(1))?;
        env.set_field(me, 1, env.global(2))?;
        env.call(0, &[])?;
        void(env)
    }),
};

/// `void(entity inflictor, entity attacker, float damage, float
/// deathtype, vector hitloc, vector force) trigger_multiple_eventdamage`:
/// a trigger that takes damage loses health; at 0 or less, it fires for
/// the attacker, through the inflictor.
pub(super) const TRIGGER_MULTIPLE_EVENTDAMAGE: Rule = Rule {
    function: "trigger_multiple_eventdamage",
    cvar: "sv_rust_trigger_logic",
    code: 0x6fc1c19a5016a9f7,
    parms: &[1, 1, 1, 1, 3, 3],
    returns: 0,
    fields: &["takedamage", "health", "enemy", "goalentity"],
    globals: &["self"],
    calls: &["trigger_multiple_fire"],
    strings: &[],
    run: RuleRun::Acts(|env, a| {
        let me = env.global(0);
        if !env.field_true(me, 0)? {
            return void(env);
        }
        let health = env.field_float(me, 1)? - f32::from_bits(a[2][0]);
        env.set_field_float(me, 1, health)?;
        if env.field_float(me, 1)? <= 0.0 {
            env.set_field(me, 2, a[1][0])?;
            env.set_field(me, 3, a[0][0])?;
            env.call(0, &[])?;
        }
        void(env)
    }),
};

/// `void(void) trigger_multiple_reset`: touched again (unless
/// `TRIGGER_SPAWNFLAG_NOTOUCH`), re-armed when shot, thinking nothing,
/// used, its team back, no think to come.
pub(super) const TRIGGER_MULTIPLE_RESET: Rule = Rule {
    function: "trigger_multiple_reset",
    cvar: "sv_rust_trigger_logic",
    code: 0xbb18f8de1c0d915d,
    parms: &[],
    returns: 0,
    fields: &["spawnflags", "touch", "max_health", "health", "takedamage", "solid", "think", "use", "team", "team_saved", "nextthink"],
    globals: &["self", "TRIGGER_SPAWNFLAG_NOTOUCH", "DAMAGE_YES"],
    calls: &["trigger_multiple_touch", "stdproc_nothing", "trigger_multiple_use"],
    strings: &[],
    run: RuleRun::Acts(|env, _| {
        let me = env.global(0);
        if bitand(env.field_float(me, 0)?, env.global_float(1) as i32) == 0.0 {
            env.set_field(me, 1, env.function(0))?;
        }
        rearm(env, me, [2, 3, 4, 5], 2)?;
        env.set_field(me, 6, env.function(1))?;
        env.set_field(me, 7, env.function(2))?;
        env.set_field(me, 8, env.field(me, 9)?)?;
        env.set_field_float(me, 10, 0.0)?;
        void(env)
    }),
};

/// `void(void) spawnfunc_trigger_once`: a `trigger_multiple` that fires
/// once (`wait` -1).
pub(super) const SPAWNFUNC_TRIGGER_ONCE: Rule = Rule {
    function: "spawnfunc_trigger_once",
    cvar: "sv_rust_trigger_logic",
    code: 0xd45b6aaa06ab95f4,
    parms: &[],
    returns: 0,
    fields: &["wait"],
    globals: &["self"],
    calls: &["spawnfunc_trigger_multiple"],
    strings: &[],
    run: RuleRun::Acts(|env, _| {
        env.set_field_float(env.global(0), 0, -1.0)?;
        env.call(0, &[])?;
        void(env)
    }),
};

/// `void(void) spawnfunc_trigger_relay`: uses its targets when used.
pub(super) const SPAWNFUNC_TRIGGER_RELAY: Rule = Rule {
    function: "spawnfunc_trigger_relay",
    cvar: "sv_rust_trigger_logic",
    code: 0xd4235eb29a836118,
    parms: &[],
    returns: 0,
    fields: &["use"],
    globals: &["self"],
    calls: &["trigger_use_targets"],
    strings: &[],
    run: RuleRun::Acts(|env, _| {
        env.set_field(env.global(0), 0, env.function(0))?;
        void(env)
    }),
};

/// `void(void) spawnfunc_trigger_delay`: a relay whose targets are used
/// `wait` seconds later (1 by default), its wait moved to `delay`.
pub(super) const SPAWNFUNC_TRIGGER_DELAY: Rule = Rule {
    function: "spawnfunc_trigger_delay",
    cvar: "sv_rust_trigger_logic",
    code: 0x30d83cd498700ff6,
    parms: &[],
    returns: 0,
    fields: &["wait", "delay", "use"],
    globals: &["self"],
    calls: &["trigger_use_targets"],
    strings: &[],
    run: RuleRun::Acts(|env, _| {
        let me = env.global(0);
        if !env.field_true(me, 0)? {
            env.set_field_float(me, 0, 1.0)?;
        }
        env.set_field(me, 1, env.field(me, 0)?)?;
        env.set_field_float(me, 0, 0.0)?;
        env.set_field(me, 2, env.function(0))?;
        void(env)
    }),
};

/// `void(void) trigger_counter_use`: one more use (per player, forced);
/// past its count, nothing; before the last, a centred "more to go" to
/// the activating player (unless `TRIGGER_SPAWNFLAG_NOMESSAGE`); at the
/// last, "Sequence completed!" and it fires for the activator.
pub(super) const TRIGGER_COUNTER_USE: Rule = Rule {
    function: "trigger_counter_use",
    cvar: "sv_rust_trigger_logic",
    code: 0x22c0c5f59bef1b0e,
    parms: &[],
    returns: 0,
    fields: &["count", "classname", "spawnflags", "enemy"],
    globals: &["self", "entity_per_player_force", "activator", "TRIGGER_SPAWNFLAG_NOMESSAGE"],
    calls: &["print_to_spec", "vm_ftos", "trigger_multiple_fire"],
    strings: &["player", "There are more to go...", "Only {1} more to go...", "Sequence completed!", ""],
    run: RuleRun::Acts(|env, _| {
        const COUNT: usize = 0;
        const CLASSNAME: usize = 1;
        const SPAWNFLAGS: usize = 2;
        const ENEMY: usize = 3;
        env.set_global(1, 1.0f32.to_bits());
        let me = env.global(0);
        let count = env.field_float(me, COUNT)? - 1.0;
        env.set_field_float(me, COUNT, count)?;
        if env.field_float(me, COUNT)? < 0.0 {
            return void(env);
        }
        // A player activating, messages on.
        let shown = |env: &mut RuleEnv| -> anyhow::Result<bool> {
            let activator = env.global(2);
            let player = env.field_is(activator, CLASSNAME, b"player")?;
            Ok(player && bitand(env.field_float(env.global(0), SPAWNFLAGS)?, env.global_float(3) as i32) == 0.0)
        };
        let empty = env.string(4);
        if env.field_float(me, COUNT)? != 0.0 {
            if shown(env)? {
                let activator = env.global(2);
                if env.field_float(env.global(0), COUNT)? >= 4.0 {
                    env.call(0, &[ent(activator), arg(PRINT_CENTER), env.string(1), empty, empty, empty])?;
                } else {
                    let count = env.call(1, &[arg(env.field_float(env.global(0), COUNT)?)])?;
                    let activator = env.global(2);
                    env.call(0, &[ent(activator), arg(PRINT_CENTER), env.string(2), count, empty, empty])?;
                }
            }
            return void(env);
        }
        if shown(env)? {
            let activator = env.global(2);
            env.call(0, &[ent(activator), arg(PRINT_CENTER), env.string(3), empty, empty, empty])?;
        }
        let me = env.global(0);
        env.set_field(me, ENEMY, env.global(2))?;
        env.call(2, &[])?;
        void(env)
    }),
};

/// `void(void) trigger_counter_reset`: its count back (`cnt`), then reset
/// as a multiple trigger.
pub(super) const TRIGGER_COUNTER_RESET: Rule = Rule {
    function: "trigger_counter_reset",
    cvar: "sv_rust_trigger_logic",
    code: 0x88bb4c5b22da2c2d,
    parms: &[],
    returns: 0,
    fields: &["count", "cnt"],
    globals: &["self"],
    calls: &["trigger_multiple_reset"],
    strings: &[],
    run: RuleRun::Acts(|env, _| {
        let me = env.global(0);
        env.set_field(me, 0, env.field(me, 1)?)?;
        env.call(0, &[])?;
        void(env)
    }),
};

/// `void(void) spawnfunc_trigger_counter`: fires once after `count` uses
/// (2 by default), kept in `cnt` for resets.
pub(super) const SPAWNFUNC_TRIGGER_COUNTER: Rule = Rule {
    function: "spawnfunc_trigger_counter",
    cvar: "sv_rust_trigger_logic",
    code: 0xfeea2140d8480e92,
    parms: &[],
    returns: 0,
    fields: &["wait", "count", "cnt", "use", "reset"],
    globals: &["self"],
    calls: &["trigger_counter_use", "trigger_counter_reset"],
    strings: &[],
    run: RuleRun::Acts(|env, _| {
        let me = env.global(0);
        env.set_field_float(me, 0, -1.0)?;
        if !env.field_true(me, 1)? {
            env.set_field_float(me, 1, 2.0)?;
        }
        env.set_field(me, 2, env.field(me, 1)?)?;
        env.set_field(me, 3, env.function(0))?;
        env.set_field(me, 4, env.function(1))?;
        void(env)
    }),
};

/// `void(void) trigger_heal_touch`: a creature taking damage, at most
/// once a second and really touching the brush, gets `health` more, up
/// to `max_health` (when below it), its health rot paused
/// (`g_balance_pause_health_rot`), and the trigger's sound.
pub(super) const TRIGGER_HEAL_TOUCH: Rule = Rule {
    function: "trigger_heal_touch",
    cvar: "sv_rust_trigger_logic",
    code: 0x4d7e77991901eaec,
    parms: &[],
    returns: 0,
    fields: &["iscreature", "takedamage", "triggerhealtime", "health", "max_health", "pauserothealth_finished", "noise"],
    globals: &["self", "other", "time", "g_balance_pause_health_rot"],
    calls: &["trigger_exact_hit", "min", "max", "vm_sound"],
    strings: &[],
    run: RuleRun::Acts(|env, _| {
        const ISCREATURE: usize = 0;
        const TAKEDAMAGE: usize = 1;
        const TRIGGERHEALTIME: usize = 2;
        const HEALTH: usize = 3;
        const MAX_HEALTH: usize = 4;
        const PAUSE: usize = 5;
        const NOISE: usize = 6;
        let other = env.global(1);
        if !env.field_true(other, ISCREATURE)? || !env.field_true(other, TAKEDAMAGE)? || !(env.field_float(other, TRIGGERHEALTIME)? < env.global_float(2)) {
            return void(env);
        }
        if !Vm::truth(env.call(0, &[])?[0]) {
            return void(env);
        }
        let other = env.global(1);
        env.set_field_float(other, TRIGGERHEALTIME, env.global_float(2) + 1.0)?;
        let me = env.global(0);
        if env.field_float(other, HEALTH)? < env.field_float(me, MAX_HEALTH)? {
            let more = env.field_float(other, HEALTH)? + env.field_float(me, HEALTH)?;
            let health = env.call(1, &[arg(more), arg(env.field_float(me, MAX_HEALTH)?)])?;
            env.set_field(env.global(1), HEALTH, health[0])?;
            let other = env.global(1);
            let until = env.global_float(2) + env.global_float(3);
            let pause = env.call(2, &[arg(env.field_float(other, PAUSE)?), arg(until)])?;
            env.set_field(env.global(1), PAUSE, pause[0])?;
            let noise = env.field(env.global(0), NOISE)?;
            env.call(3, &[ent(env.global(1)), arg(CHAN_AUTO), [noise, 0, 0], arg(VOL_BASE), arg(ATTN_NORM)])?;
        }
        void(env)
    }),
};

/// `void(void) spawnfunc_trigger_heal`: a healing brush: 10 health a
/// second by default, up to 200, the medium health's sound.
pub(super) const SPAWNFUNC_TRIGGER_HEAL: Rule = Rule {
    function: "spawnfunc_trigger_heal",
    cvar: "sv_rust_trigger_logic",
    code: 0x187724c90eba71d8,
    parms: &[],
    returns: 0,
    fields: &["touch", "health", "max_health", "noise"],
    globals: &["self"],
    calls: &["trigger_solid_brush_init", "trigger_heal_touch", "precache_sound"],
    strings: &["misc/mediumhealth.wav"],
    run: RuleRun::Acts(|env, _| {
        env.call(0, &[])?;
        let me = env.global(0);
        env.set_field(me, 0, env.function(1))?;
        if !env.field_true(me, 1)? {
            env.set_field_float(me, 1, 10.0)?;
        }
        if !env.field_true(me, 2)? {
            env.set_field_float(me, 2, 200.0)?;
        }
        if env.vm.string(env.field(me, 3)? as i32).is_empty() {
            env.set_field(me, 3, env.string(0)[0])?;
        }
        let noise = env.field(me, 3)?;
        env.call(2, &[[noise, 0, 0]])?;
        void(env)
    }),
};

/// `void(void) trigger_flipflop_use`: switched; uses its targets when on.
pub(super) const TRIGGER_FLIPFLOP_USE: Rule = Rule {
    function: "trigger_flipflop_use",
    cvar: "sv_rust_trigger_logic",
    code: 0xf2762f369520b679,
    parms: &[],
    returns: 0,
    fields: &["state"],
    globals: &["self"],
    calls: &["trigger_use_targets"],
    strings: &[],
    run: RuleRun::Acts(|env, _| {
        let me = env.global(0);
        let on = !env.field_true(me, 0)?;
        env.set_field_float(me, 0, flag(on))?;
        if on {
            env.call(0, &[])?;
        }
        void(env)
    }),
};

/// `void(void) spawnfunc_trigger_flipflop`: lets every second use
/// through; on at first with `spawnflags & 1`; reset by itself.
pub(super) const SPAWNFUNC_TRIGGER_FLIPFLOP: Rule = Rule {
    function: "spawnfunc_trigger_flipflop",
    cvar: "sv_rust_trigger_logic",
    code: 0xc22bf4683681ba12,
    parms: &[],
    returns: 0,
    fields: &["spawnflags", "state", "use", "reset"],
    globals: &["self"],
    calls: &["trigger_flipflop_use", "spawnfunc_trigger_flipflop"],
    strings: &[],
    run: RuleRun::Acts(|env, _| {
        let me = env.global(0);
        if bitand(env.field_float(me, 0)?, 1) != 0.0 {
            env.set_field_float(me, 1, 1.0)?;
        }
        env.set_field(me, 2, env.function(0))?;
        env.set_field(me, 3, env.function(1))?;
        void(env)
    }),
};

/// `void(void) trigger_monoflop_use`: used, it goes off again `wait`
/// seconds later (the delay restarted), for the activator; it goes on
/// (its targets used) unless already on.
pub(super) const TRIGGER_MONOFLOP_USE: Rule = Rule {
    function: "trigger_monoflop_use",
    cvar: "sv_rust_trigger_logic",
    code: 0x6cb137c5f44eacf0,
    parms: &[],
    returns: 0,
    fields: &["nextthink", "wait", "enemy", "state"],
    globals: &["self", "time", "activator"],
    calls: &["trigger_use_targets"],
    strings: &[],
    run: RuleRun::Acts(|env, _| {
        let me = env.global(0);
        env.set_field_float(me, 0, env.global_float(1) + env.field_float(me, 1)?)?;
        env.set_field(me, 2, env.global(2))?;
        if env.field_true(me, 3)? {
            return void(env);
        }
        env.set_field_float(me, 3, 1.0)?;
        env.call(0, &[])?;
        void(env)
    }),
};

/// `void(void) trigger_monoflop_fixed_use`: as
/// [`TRIGGER_MONOFLOP_USE`], but a use while on changes nothing.
pub(super) const TRIGGER_MONOFLOP_FIXED_USE: Rule = Rule {
    function: "trigger_monoflop_fixed_use",
    cvar: "sv_rust_trigger_logic",
    code: 0x8fc492c40da20f6e,
    parms: &[],
    returns: 0,
    fields: &["state", "nextthink", "wait", "enemy"],
    globals: &["self", "time", "activator"],
    calls: &["trigger_use_targets"],
    strings: &[],
    run: RuleRun::Acts(|env, _| {
        let me = env.global(0);
        if env.field_true(me, 0)? {
            return void(env);
        }
        env.set_field_float(me, 1, env.global_float(1) + env.field_float(me, 2)?)?;
        env.set_field_float(me, 0, 1.0)?;
        env.set_field(me, 3, env.global(2))?;
        env.call(0, &[])?;
        void(env)
    }),
};

/// `void(void) trigger_monoflop_think`: off again, its targets used by
/// the last activator.
pub(super) const TRIGGER_MONOFLOP_THINK: Rule = Rule {
    function: "trigger_monoflop_think",
    cvar: "sv_rust_trigger_logic",
    code: 0xf4ca8ea20ff145aa,
    parms: &[],
    returns: 0,
    fields: &["state", "enemy"],
    globals: &["self", "activator"],
    calls: &["trigger_use_targets"],
    strings: &[],
    run: RuleRun::Acts(|env, _| {
        let me = env.global(0);
        env.set_field_float(me, 0, 0.0)?;
        env.set_global(1, env.field(me, 1)?);
        env.call(0, &[])?;
        void(env)
    }),
};

/// `void(void) trigger_monoflop_reset`: off, no think to come.
pub(super) const TRIGGER_MONOFLOP_RESET: Rule = Rule {
    function: "trigger_monoflop_reset",
    cvar: "sv_rust_trigger_logic",
    code: 0x58f8034c072381b6,
    parms: &[],
    returns: 0,
    fields: &["state", "nextthink"],
    globals: &["self"],
    calls: &[],
    strings: &[],
    run: RuleRun::Acts(|env, _| {
        let me = env.global(0);
        env.set_field_float(me, 0, 0.0)?;
        env.set_field_float(me, 1, 0.0)?;
        void(env)
    }),
};

/// `void(void) spawnfunc_trigger_monoflop`: one use makes an "on" then,
/// `wait` seconds later (1 by default), an "off"; the delay fixed by the
/// first use with `spawnflags & 1`.
pub(super) const SPAWNFUNC_TRIGGER_MONOFLOP: Rule = Rule {
    function: "spawnfunc_trigger_monoflop",
    cvar: "sv_rust_trigger_logic",
    code: 0xbcf637b1994a1d49,
    parms: &[],
    returns: 0,
    fields: &["wait", "spawnflags", "use", "think", "state", "reset"],
    globals: &["self"],
    calls: &["trigger_monoflop_fixed_use", "trigger_monoflop_use", "trigger_monoflop_think", "trigger_monoflop_reset"],
    strings: &[],
    run: RuleRun::Acts(|env, _| {
        let me = env.global(0);
        if !env.field_true(me, 0)? {
            env.set_field_float(me, 0, 1.0)?;
        }
        let fixed = bitand(env.field_float(me, 1)?, 1) != 0.0;
        env.set_field(me, 2, env.function(if fixed { 0 } else { 1 }))?;
        env.set_field(me, 3, env.function(2))?;
        env.set_field_float(me, 4, 0.0)?;
        env.set_field(me, 5, env.function(3))?;
        void(env)
    }),
};

/// `void(void) trigger_multivibrator_send`: on for `wait` seconds, off
/// for `respawntime`, shifted by `phase`: its targets used (by itself)
/// at each change; it thinks again 0.01 s after the current part ends.
pub(super) const TRIGGER_MULTIVIBRATOR_SEND: Rule = Rule {
    function: "trigger_multivibrator_send",
    cvar: "sv_rust_trigger_logic",
    code: 0xe242a15e214ac733,
    parms: &[],
    returns: 0,
    fields: &["phase", "wait", "respawntime", "state", "nextthink"],
    globals: &["self", "time", "activator"],
    calls: &["floor", "trigger_use_targets"],
    strings: &[],
    run: RuleRun::Acts(|env, _| {
        const PHASE: usize = 0;
        const WAIT: usize = 1;
        const RESPAWNTIME: usize = 2;
        const STATE: usize = 3;
        const NEXTTHINK: usize = 4;
        let me = env.global(0);
        let time = env.global_float(1);
        let (phase, wait, off) = (env.field_float(me, PHASE)?, env.field_float(me, WAIT)?, env.field_float(me, RESPAWNTIME)?);
        let cycles = f32::from_bits(env.call(0, &[arg(qdiv(time + phase, wait + off))])?[0]);
        let me = env.global(0);
        let (wait, off, phase) = (env.field_float(me, WAIT)?, env.field_float(me, RESPAWNTIME)?, env.field_float(me, PHASE)?);
        let start = cycles * (wait + off) - phase;
        let on = time < start + env.field_float(me, WAIT)?;
        env.set_global(2, me);
        if env.field_float(me, STATE)? != flag(on) {
            env.call(1, &[])?;
        }
        let me = env.global(0);
        env.set_field_float(me, STATE, flag(on))?;
        let next = if on {
            start + env.field_float(me, WAIT)? + HUNDREDTH
        } else {
            start + env.field_float(me, WAIT)? + env.field_float(me, RESPAWNTIME)? + HUNDREDTH
        };
        env.set_field_float(me, NEXTTHINK, next)?;
        void(env)
    }),
};

/// `void(void) trigger_multivibrator_toggle`: used, it starts (when not
/// thinking) or stops, an "off" sent if it was on.
pub(super) const TRIGGER_MULTIVIBRATOR_TOGGLE: Rule = Rule {
    function: "trigger_multivibrator_toggle",
    cvar: "sv_rust_trigger_logic",
    code: 0x22e6568c255da5c6,
    parms: &[],
    returns: 0,
    fields: &["nextthink", "state"],
    globals: &["self"],
    calls: &["trigger_multivibrator_send", "trigger_use_targets"],
    strings: &[],
    run: RuleRun::Acts(|env, _| {
        let me = env.global(0);
        if env.field_float(me, 0)? == 0.0 {
            env.call(0, &[])?;
            return void(env);
        }
        if env.field_true(me, 1)? {
            env.call(1, &[])?;
            env.set_field_float(env.global(0), 1, 0.0)?;
        }
        env.set_field_float(env.global(0), 0, 0.0)?;
        void(env)
    }),
};

/// `void(void) trigger_multivibrator_reset`: waits for a use, or runs
/// from the first second with `spawnflags & 1` (START_ON).
pub(super) const TRIGGER_MULTIVIBRATOR_RESET: Rule = Rule {
    function: "trigger_multivibrator_reset",
    cvar: "sv_rust_trigger_logic",
    code: 0x45e5bbe923cc5177,
    parms: &[],
    returns: 0,
    fields: &["spawnflags", "nextthink"],
    globals: &["self", "time"],
    calls: &["max"],
    strings: &[],
    run: RuleRun::Acts(|env, _| {
        let me = env.global(0);
        if bitand(env.field_float(me, 0)?, 1) == 0.0 {
            env.set_field_float(me, 1, 0.0)?;
        } else {
            let at = env.call(0, &[arg(1.0), arg(env.global_float(1))])?;
            env.set_field(env.global(0), 1, at[0])?;
        }
        void(env)
    }),
};

/// `void(void) spawnfunc_trigger_multivibrator`: repeatedly uses its
/// targets, on for `wait` (1 by default) and off for `respawntime` (the
/// wait by default); toggled by use; when targeted, waiting for a use
/// unless START_ON.
pub(super) const SPAWNFUNC_TRIGGER_MULTIVIBRATOR: Rule = Rule {
    function: "spawnfunc_trigger_multivibrator",
    cvar: "sv_rust_trigger_logic",
    code: 0xfe5e861b7dca32d8,
    parms: &[],
    returns: 0,
    fields: &["wait", "respawntime", "state", "use", "think", "nextthink", "nottargeted", "targetname"],
    globals: &["self", "time"],
    calls: &["trigger_multivibrator_toggle", "trigger_multivibrator_send", "trigger_multivibrator_reset"],
    strings: &[],
    run: RuleRun::Acts(|env, _| {
        let me = env.global(0);
        if !env.field_true(me, 0)? {
            env.set_field_float(me, 0, 1.0)?;
        }
        if !env.field_true(me, 1)? {
            env.set_field(me, 1, env.field(me, 0)?)?;
        }
        env.set_field_float(me, 2, 0.0)?;
        env.set_field(me, 3, env.function(0))?;
        env.set_field(me, 4, env.function(1))?;
        env.set_field(me, 5, env.global(1))?;
        // `TARGET_IS_TARGETED`.
        if !env.field_true(me, 6)? && !env.vm.string(env.field(me, 7)? as i32).is_empty() {
            env.call(2, &[])?;
        }
        void(env)
    }),
};

/// `void(void) trigger_gamestart_use`: its targets used (by itself),
/// then gone.
pub(super) const TRIGGER_GAMESTART_USE: Rule = Rule {
    function: "trigger_gamestart_use",
    cvar: "sv_rust_trigger_logic",
    code: 0x9e8b4448b1f55bed,
    parms: &[],
    returns: 0,
    fields: &[],
    globals: &["self", "activator"],
    calls: &["trigger_use_targets", "remove"],
    strings: &[],
    run: RuleRun::Acts(|env, _| {
        env.set_global(1, env.global(0));
        env.call(0, &[])?;
        env.call(1, &[ent(env.global(0))])?;
        void(env)
    }),
};

/// `void(void) spawnfunc_trigger_gamestart`: uses its targets once the
/// map started, `wait` seconds after it (`map_starttime`), or when the
/// entities find their targets (`INITPRIO_FINDTARGET`, 4) without a
/// wait; spawned again at a reset (`reset2`).
pub(super) const SPAWNFUNC_TRIGGER_GAMESTART: Rule = Rule {
    function: "spawnfunc_trigger_gamestart",
    cvar: "sv_rust_trigger_logic",
    code: 0xa172fb443fa34d94,
    parms: &[],
    returns: 0,
    fields: &["use", "reset2", "wait", "think", "nextthink"],
    globals: &["self", "map_starttime"],
    calls: &["trigger_gamestart_use", "spawnfunc_trigger_gamestart", "entity_initialize"],
    strings: &[],
    run: RuleRun::Acts(|env, _| {
        let me = env.global(0);
        env.set_field(me, 0, env.function(0))?;
        env.set_field(me, 1, env.function(1))?;
        if env.field_true(me, 2)? {
            env.set_field(me, 3, env.field(me, 0)?)?;
            env.set_field_float(me, 4, env.global_float(1) + env.field_float(me, 2)?)?;
        } else {
            env.call(2, &[ent(me), [env.function(0), 0, 0], arg(4.0)])?;
        }
        void(env)
    }),
};

/// `void(void) trigger_relay_teamcheck_use`: an activator with a team
/// passes when of the relay's team (or, with `spawnflags & 2`, of
/// another); one without passes with `spawnflags & 1`.
pub(super) const TRIGGER_RELAY_TEAMCHECK_USE: Rule = Rule {
    function: "trigger_relay_teamcheck_use",
    cvar: "sv_rust_trigger_logic",
    code: 0xb5a9e3bff873f46f,
    parms: &[],
    returns: 0,
    fields: &["team", "spawnflags"],
    globals: &["self", "activator"],
    calls: &["trigger_use_targets"],
    strings: &[],
    run: RuleRun::Acts(|env, _| {
        let (me, activator) = (env.global(0), env.global(1));
        let pass = if env.field_true(activator, 0)? {
            let same = env.field_float(activator, 0)? == env.field_float(me, 0)?;
            if bitand(env.field_float(me, 1)?, 2) != 0.0 { !same } else { same }
        } else {
            bitand(env.field_float(me, 1)?, 1) != 0.0
        };
        if pass {
            env.call(0, &[])?;
        }
        void(env)
    }),
};

/// `void(void) trigger_relay_teamcheck_reset`: its team back.
pub(super) const TRIGGER_RELAY_TEAMCHECK_RESET: Rule = Rule {
    function: "trigger_relay_teamcheck_reset",
    cvar: "sv_rust_trigger_logic",
    code: 0x774d8fa9f6a0548c,
    parms: &[],
    returns: 0,
    fields: &["team", "team_saved"],
    globals: &["self"],
    calls: &[],
    strings: &[],
    run: RuleRun::Acts(|env, _| {
        let me = env.global(0);
        env.set_field(me, 0, env.field(me, 1)?)?;
        void(env)
    }),
};

/// `void(void) spawnfunc_trigger_relay_teamcheck`: a relay that checks
/// the activator's team, its team kept for resets.
pub(super) const SPAWNFUNC_TRIGGER_RELAY_TEAMCHECK: Rule = Rule {
    function: "spawnfunc_trigger_relay_teamcheck",
    cvar: "sv_rust_trigger_logic",
    code: 0xb442a8a2d850e068,
    parms: &[],
    returns: 0,
    fields: &["team_saved", "team", "use", "reset"],
    globals: &["self"],
    calls: &["trigger_relay_teamcheck_use", "trigger_relay_teamcheck_reset"],
    strings: &[],
    run: RuleRun::Acts(|env, _| {
        let me = env.global(0);
        env.set_field(me, 0, env.field(me, 1)?)?;
        env.set_field(me, 2, env.function(0))?;
        env.set_field(me, 3, env.function(1))?;
        void(env)
    }),
};

/// `void(void) trigger_disablerelay_use`: each relay it targets switched
/// off (used without using its targets) or back on; a warning printed
/// unless it switched some one way and none the other.
pub(super) const TRIGGER_DISABLERELAY_USE: Rule = Rule {
    function: "trigger_disablerelay_use",
    cvar: "sv_rust_trigger_logic",
    code: 0xe08999a8741f48e1,
    parms: &[],
    returns: 0,
    fields: &["target", "targetname", "use"],
    globals: &["self"],
    calls: &["find", "trigger_use_targets", "trigger_dont_use_targets", "vm_ftos", "print"],
    strings: &["Invalid use of trigger_disablerelay: ", " relays were on, ", " relays were off!\n"],
    run: RuleRun::Acts(|env, _| {
        const TARGET: usize = 0;
        const TARGETNAME: usize = 1;
        const USE: usize = 2;
        let (on, off) = (env.function(1), env.function(2));
        let (mut a, mut b) = (0.0f32, 0.0f32);
        let mut e = 0;
        loop {
            let target = env.field(env.global(0), TARGET)?;
            e = env.call(0, &[ent(e), [env.field_ofs(TARGETNAME), 0, 0], [target, 0, 0]])?[0];
            if e == 0 {
                break;
            }
            let used = env.field(e, USE)?;
            if used == on {
                env.set_field(e, USE, off)?;
                a += 1.0;
            } else if used == off {
                env.set_field(e, USE, on)?;
                b += 1.0;
            }
        }
        if (a == 0.0) == (b == 0.0) {
            let a = env.call(3, &[arg(a)])?;
            let b = env.call(3, &[arg(b)])?;
            env.call(4, &[env.string(0), a, env.string(1), b, env.string(2)])?;
        }
        void(env)
    }),
};

/// `void(void) spawnfunc_trigger_disablerelay`: switches the relays it
/// targets when used.
pub(super) const SPAWNFUNC_TRIGGER_DISABLERELAY: Rule = Rule {
    function: "spawnfunc_trigger_disablerelay",
    cvar: "sv_rust_trigger_logic",
    code: 0x576d0930b1aaf881,
    parms: &[],
    returns: 0,
    fields: &["use"],
    globals: &["self"],
    calls: &["trigger_disablerelay_use"],
    strings: &[],
    run: RuleRun::Acts(|env, _| {
        env.set_field(env.global(0), 0, env.function(0))?;
        void(env)
    }),
};

/// `void(void) trigger_always_init`: its targets used at once (a think
/// now).
pub(super) const TRIGGER_ALWAYS_INIT: Rule = Rule {
    function: "trigger_always_init",
    cvar: "sv_rust_trigger_logic",
    code: 0x18c844af92ffca7a,
    parms: &[],
    returns: 0,
    fields: &["nextthink", "think"],
    globals: &["self", "time"],
    calls: &["trigger_use_targets"],
    strings: &[],
    run: RuleRun::Acts(|env, _| {
        let me = env.global(0);
        env.set_field(me, 0, env.global(1))?;
        env.set_field(me, 1, env.function(0))?;
        void(env)
    }),
};

/// `void(void) spawnfunc_trigger_always`: uses its targets once the map
/// runs (per player, forced; `INITPRIO_LAST`, 8, unless the entities are
/// per player) and at each reset.
pub(super) const SPAWNFUNC_TRIGGER_ALWAYS: Rule = Rule {
    function: "spawnfunc_trigger_always",
    cvar: "sv_rust_trigger_logic",
    code: 0x3ef66a993df2be87,
    parms: &[],
    returns: 0,
    fields: &["reset"],
    globals: &["self", "entity_per_player_force", "entity_per_player_entities"],
    calls: &["trigger_always_init", "entity_initialize"],
    strings: &[],
    run: RuleRun::Acts(|env, _| {
        env.set_global(1, 1.0f32.to_bits());
        let me = env.global(0);
        env.set_field(me, 0, env.function(0))?;
        if !Vm::truth(env.global(2)) {
            env.call(1, &[ent(me), [env.function(0), 0, 0], arg(8.0)])?;
        }
        void(env)
    }),
};

/// `string(string curtarget) trigger_cycle_find_next_target`: the
/// `chaintarget` of the first entity named `curtarget` that has one;
/// without one, the QuakeC's error (left to it).
pub(super) const TRIGGER_CYCLE_FIND_NEXT_TARGET: Rule = Rule {
    function: "trigger_cycle_find_next_target",
    cvar: "sv_rust_trigger_logic",
    code: 0xbb84894b164dafc2,
    parms: &[1],
    returns: 1,
    fields: &["targetname", "chaintarget"],
    globals: &[],
    calls: &["find"],
    strings: &[],
    run: RuleRun::Acts(|env, a| {
        let mut e = 0;
        loop {
            e = env.call(0, &[ent(e), [env.field_ofs(0), 0, 0], [a[0][0], 0, 0]])?[0];
            if e == 0 {
                // "trigger_cycle: broken chain": the QuakeC's error.
                return Ok(None);
            }
            let chain = env.field(e, 1)?;
            if Vm::truth(chain) {
                return Ok(Some([chain, 0, 0]));
            }
        }
    }),
};

/// `void(void) trigger_cycle_reset`: back to its first target (kept in
/// `netname`).
pub(super) const TRIGGER_CYCLE_RESET: Rule = Rule {
    function: "trigger_cycle_reset",
    cvar: "sv_rust_trigger_logic",
    code: 0xfe09c25db7a7160f,
    parms: &[],
    returns: 0,
    fields: &["target", "netname"],
    globals: &["self"],
    calls: &[],
    strings: &[],
    run: RuleRun::Acts(|env, _| {
        let me = env.global(0);
        env.set_field(me, 0, env.field(me, 1)?)?;
        void(env)
    }),
};

/// `void(void) trigger_cycle_use`: its current targets used, then the
/// next ones in the chain (their `chaintarget`) used too, each once.
pub(super) const TRIGGER_CYCLE_USE: Rule = Rule {
    function: "trigger_cycle_use",
    cvar: "sv_rust_trigger_logic",
    code: 0xdd58199f4cc7bc10,
    parms: &[],
    returns: 0,
    fields: &["target"],
    globals: &["self"],
    calls: &["trigger_use_targets_prevent_reuse", "trigger_cycle_find_next_target"],
    strings: &[],
    run: RuleRun::Acts(|env, _| {
        env.call(0, &[])?;
        let me = env.global(0);
        let target = env.field(me, 0)?;
        let next = env.call(1, &[[target, 0, 0]])?;
        env.set_field(me, 0, next[0])?;
        env.call(0, &[])?;
        void(env)
    }),
};

/// `void(void) spawnfunc_trigger_cycle`: uses a chain of targets in
/// turn, its first kept for resets.
pub(super) const SPAWNFUNC_TRIGGER_CYCLE: Rule = Rule {
    function: "spawnfunc_trigger_cycle",
    cvar: "sv_rust_trigger_logic",
    code: 0x857ad8c56e6c1b,
    parms: &[],
    returns: 0,
    fields: &["netname", "target", "use", "reset"],
    globals: &["self"],
    calls: &["trigger_cycle_use", "trigger_cycle_reset"],
    strings: &[],
    run: RuleRun::Acts(|env, _| {
        let me = env.global(0);
        env.set_field(me, 0, env.field(me, 1)?)?;
        env.set_field(me, 2, env.function(0))?;
        env.set_field(me, 3, env.function(1))?;
        void(env)
    }),
};

/// `void(void) trigger_killcredit_use`: for `wait` seconds, a creature
/// touching it is pushed by the activator (credited for its death).
pub(super) const TRIGGER_KILLCREDIT_USE: Rule = Rule {
    function: "trigger_killcredit_use",
    cvar: "sv_rust_trigger_logic",
    code: 0xd185a5925619901b,
    parms: &[],
    returns: 0,
    fields: &["enemy", "solid", "think", "reset", "nextthink", "wait"],
    globals: &["self", "activator", "time"],
    calls: &[],
    strings: &[],
    run: RuleRun::Acts(|env, _| {
        let me = env.global(0);
        env.set_field(me, 0, env.global(1))?;
        // `VM_SOLID_TRIGGER`.
        env.set_field_float(me, 1, 1.0)?;
        env.set_field(me, 2, env.field(me, 3)?)?;
        env.set_field_float(me, 4, env.global_float(2) + env.field_float(me, 5)?)?;
        void(env)
    }),
};

/// `void(void) trigger_killcredit_reset`: no one to credit, not solid,
/// thinking nothing.
pub(super) const TRIGGER_KILLCREDIT_RESET: Rule = Rule {
    function: "trigger_killcredit_reset",
    cvar: "sv_rust_trigger_logic",
    code: 0xd951889fed917fb1,
    parms: &[],
    returns: 0,
    fields: &["enemy", "solid", "think"],
    globals: &["self"],
    calls: &["stdproc_nothing"],
    strings: &[],
    run: RuleRun::Acts(|env, _| {
        let me = env.global(0);
        env.set_field(me, 0, 0)?;
        // `VM_SOLID_NOT`.
        env.set_field_float(me, 1, 0.0)?;
        env.set_field(me, 2, env.function(0))?;
        void(env)
    }),
};

/// `void(void) trigger_killcredit_touch`: a creature touching it counts
/// as pushed by its activator (`pusher`) for `g_maxpushtime` seconds.
pub(super) const TRIGGER_KILLCREDIT_TOUCH: Rule = Rule {
    function: "trigger_killcredit_touch",
    cvar: "sv_rust_trigger_logic",
    code: 0x2773b834afabedbd,
    parms: &[],
    returns: 0,
    fields: &["iscreature", "pushltime", "pusher", "enemy"],
    globals: &["self", "other", "time", "g_maxpushtime"],
    calls: &[],
    strings: &[],
    run: RuleRun::Acts(|env, _| {
        let other = env.global(1);
        if !env.field_true(other, 0)? {
            return void(env);
        }
        env.set_field_float(other, 1, env.global_float(2) + env.global_float(3))?;
        env.set_field(other, 2, env.field(env.global(0), 3)?)?;
        void(env)
    }),
};

/// `void(void) spawnfunc_trigger_killcredit`: a brush crediting kills to
/// its activator for `wait` seconds (3 when not positive), reset at once.
pub(super) const SPAWNFUNC_TRIGGER_KILLCREDIT: Rule = Rule {
    function: "spawnfunc_trigger_killcredit",
    cvar: "sv_rust_trigger_logic",
    code: 0x31d3930453adb0df,
    parms: &[],
    returns: 0,
    fields: &["wait", "use", "reset", "touch"],
    globals: &["self"],
    calls: &["trigger_solid_brush_init", "trigger_killcredit_use", "trigger_killcredit_reset", "trigger_killcredit_touch"],
    strings: &[],
    run: RuleRun::Acts(|env, _| {
        env.call(0, &[])?;
        let me = env.global(0);
        if env.field_float(me, 0)? <= 0.0 {
            env.set_field_float(me, 0, 3.0)?;
        }
        env.set_field(me, 1, env.function(1))?;
        env.set_field(me, 2, env.function(2))?;
        env.set_field(me, 3, env.function(3))?;
        let reset = env.field(me, 2)?;
        env.call_function(reset as usize, &[])?;
        void(env)
    }),
};

/// `void(void) trigger_relay_chance_use`: its targets used with the
/// chance `cnt`.
pub(super) const TRIGGER_RELAY_CHANCE_USE: Rule = Rule {
    function: "trigger_relay_chance_use",
    cvar: "sv_rust_trigger_logic",
    code: 0xd1cce6b6d9406ba4,
    parms: &[],
    returns: 0,
    fields: &["cnt"],
    globals: &["self"],
    calls: &["random", "trigger_use_targets"],
    strings: &[],
    run: RuleRun::Acts(|env, _| {
        let r = f32::from_bits(env.call(0, &[])?[0]);
        if r < env.field_float(env.global(0), 0)? {
            env.call(1, &[])?;
        }
        void(env)
    }),
};

/// `void(void) spawnfunc_trigger_relay_chance`: a relay passing half the
/// uses by default (`cnt`); spawned again at a reset.
pub(super) const SPAWNFUNC_TRIGGER_RELAY_CHANCE: Rule = Rule {
    function: "spawnfunc_trigger_relay_chance",
    cvar: "sv_rust_trigger_logic",
    code: 0x7623d2dcbf092ee5,
    parms: &[],
    returns: 0,
    fields: &["classname", "cnt", "use", "reset"],
    globals: &["self"],
    calls: &["trigger_relay_chance_use", "spawnfunc_trigger_relay_chance"],
    strings: &["trigger_relay"],
    run: RuleRun::Acts(|env, _| {
        let me = env.global(0);
        env.set_field(me, 0, env.string(0)[0])?;
        if !env.field_true(me, 1)? {
            env.set_field_float(me, 1, 0.5)?;
        }
        env.set_field(me, 2, env.function(0))?;
        env.set_field(me, 3, env.function(1))?;
        void(env)
    }),
};

/// `float(entity e, float f, vector v, string s, entity e2)
/// trigger_relay_random_use_target`: a target marked used now and put
/// in the random draw (weight 1); `FALSE`, to go on to the next.
pub(super) const TRIGGER_RELAY_RANDOM_USE_TARGET: Rule = Rule {
    function: "trigger_relay_random_use_target",
    cvar: "sv_rust_trigger_logic",
    code: 0x9180e55d051cd40d,
    parms: &[1, 1, 3, 1, 1],
    returns: 1,
    fields: &["sub_target_used"],
    globals: &["time"],
    calls: &["random_selection_add"],
    strings: &[],
    run: RuleRun::Acts(|env, a| {
        let e = a[0][0];
        env.set_field(e, 0, env.global(0))?;
        env.call(0, &[ent(e), arg(0.0), [0, 0, 0], arg(1.0), arg(1.0)])?;
        Ok(Some([0, 0, 0]))
    }),
};

/// `void(void) trigger_relay_random_use`: one of its targets, drawn at
/// random, used.
pub(super) const TRIGGER_RELAY_RANDOM_USE: Rule = Rule {
    function: "trigger_relay_random_use",
    cvar: "sv_rust_trigger_logic",
    code: 0xbe2b3298eda82170,
    parms: &[],
    returns: 0,
    fields: &["sub_target_used"],
    globals: &["self", "random_selection_chosen_ent"],
    calls: &["random_selection_init", "trigger_for_each_target", "trigger_relay_random_use_target", "trigger_use_targets_prevent_reuse"],
    strings: &[],
    run: RuleRun::Acts(|env, _| {
        env.call(0, &[])?;
        let me = env.global(0);
        let zero = [0, 0, 0];
        env.call(1, &[ent(me), [env.function(2), 0, 0], arg(0.0), zero, zero, zero, zero])?;
        let chosen = env.global(1);
        if chosen != 0 {
            env.set_field_float(chosen, 0, -1.0)?;
            env.call(3, &[])?;
        }
        void(env)
    }),
};

/// `void(void) spawnfunc_trigger_relay_random`: a relay using one of its
/// targets at random; spawned again at a reset.
pub(super) const SPAWNFUNC_TRIGGER_RELAY_RANDOM: Rule = Rule {
    function: "spawnfunc_trigger_relay_random",
    cvar: "sv_rust_trigger_logic",
    code: 0x3edfa57ce3c7d8d5,
    parms: &[],
    returns: 0,
    fields: &["classname", "use", "reset"],
    globals: &["self"],
    calls: &["trigger_relay_random_use", "spawnfunc_trigger_relay_random"],
    strings: &["trigger_relay"],
    run: RuleRun::Acts(|env, _| {
        let me = env.global(0);
        env.set_field(me, 0, env.string(0)[0])?;
        env.set_field(me, 1, env.function(0))?;
        env.set_field(me, 2, env.function(1))?;
        void(env)
    }),
};

/// `void(void) trigger_relay_foreachplayer_use`: its targets used once
/// for each player (`PLAYER_FOR_EACH`: the clients' slots, `FL_CLIENT`
/// and the `player` class), each the activator in turn; the activator
/// back after. The loop goes on from the `activator` global, as the
/// QuakeC's does.
pub(super) const TRIGGER_RELAY_FOREACHPLAYER_USE: Rule = Rule {
    function: "trigger_relay_foreachplayer_use",
    cvar: "sv_rust_trigger_logic",
    code: 0x6cb8f4d2eceec43a,
    parms: &[],
    returns: 0,
    fields: &["flags", "classname"],
    globals: &["activator", "client_max_count"],
    calls: &["nextent", "vm_num_for_edict", "trigger_use_targets"],
    strings: &[],
    run: RuleRun::Acts(|env, _| {
        let old = env.global(0);
        env.set_global(0, 0);
        loop {
            let next = env.call(0, &[ent(env.global(0))])?[0];
            env.set_global(0, next);
            if next == 0 {
                break;
            }
            let number = f32::from_bits(env.call(1, &[ent(next)])?[0]);
            if !(number <= env.global_float(1)) {
                break;
            }
            let activator = env.global(0);
            // `FL_CLIENT`.
            if bitand(env.field_float(activator, 0)?, 8) != 0.0 && env.field_is(activator, 1, b"player")? {
                env.call(2, &[])?;
            }
        }
        env.set_global(0, old);
        void(env)
    }),
};

/// `void(void) spawnfunc_trigger_relay_foreachplayer`: a relay using its
/// targets for each player; spawned again at a reset.
pub(super) const SPAWNFUNC_TRIGGER_RELAY_FOREACHPLAYER: Rule = Rule {
    function: "spawnfunc_trigger_relay_foreachplayer",
    cvar: "sv_rust_trigger_logic",
    code: 0x970843ebabcaf937,
    parms: &[],
    returns: 0,
    fields: &["classname", "use", "reset"],
    globals: &["self"],
    calls: &["trigger_relay_foreachplayer_use", "spawnfunc_trigger_relay_foreachplayer"],
    strings: &["trigger_relay"],
    run: RuleRun::Acts(|env, _| {
        let me = env.global(0);
        env.set_field(me, 0, env.string(0)[0])?;
        env.set_field(me, 1, env.function(0))?;
        env.set_field(me, 2, env.function(1))?;
        void(env)
    }),
};

/// `void(void) trigger_roundstate_warmup_init`: its targets used (by
/// itself) as the warmup begins.
pub(super) const TRIGGER_ROUNDSTATE_WARMUP_INIT: Rule = Rule {
    function: "trigger_roundstate_warmup_init",
    cvar: "sv_rust_trigger_logic",
    code: 0xec711c2e193143fb,
    parms: &[],
    returns: 0,
    fields: &[],
    globals: &["self", "activator"],
    calls: &["trigger_use_targets"],
    strings: &[],
    run: RuleRun::Acts(|env, _| {
        env.set_global(1, env.global(0));
        env.call(0, &[])?;
        void(env)
    }),
};

/// `void(void) trigger_roundstate_warmup`: at each warmup's reset, its
/// targets used once the entities find their targets
/// (`INITPRIO_FINDTARGET`, 4).
pub(super) const TRIGGER_ROUNDSTATE_WARMUP: Rule = Rule {
    function: "trigger_roundstate_warmup",
    cvar: "sv_rust_trigger_logic",
    code: 0xcc0833675a6724e7,
    parms: &[],
    returns: 0,
    fields: &["reset2"],
    globals: &["self"],
    calls: &["trigger_roundstate_warmup", "trigger_roundstate_warmup_init", "entity_initialize"],
    strings: &[],
    run: RuleRun::Acts(|env, _| {
        let me = env.global(0);
        env.set_field(me, 0, env.function(0))?;
        env.call(2, &[ent(me), [env.function(1), 0, 0], arg(4.0)])?;
        void(env)
    }),
};

/// `void(void) spawnfunc_trigger_roundstate`: a relay used at the game's
/// start (`cnt` 0, `ROUNDSTATE_GAMEINIT`) or at each warmup (`cnt` 4,
/// `ROUNDSTATE_WARMUP`). Another state is left to the QuakeC, whose
/// warning passes the number where `print` expects a string.
pub(super) const SPAWNFUNC_TRIGGER_ROUNDSTATE: Rule = Rule {
    function: "spawnfunc_trigger_roundstate",
    cvar: "sv_rust_trigger_logic",
    code: 0x75700d0db78e9439,
    parms: &[],
    returns: 0,
    fields: &["classname", "reset2", "use", "cnt"],
    globals: &["self"],
    calls: &["spawnfunc_trigger_roundstate", "trigger_use_targets", "trigger_gamestart_use", "entity_initialize", "trigger_roundstate_warmup"],
    strings: &["trigger_roundstate"],
    run: RuleRun::Acts(|env, _| {
        let me = env.global(0);
        let cnt = env.field_float(me, 3)?;
        if cnt != 0.0 && cnt != 4.0 {
            return Ok(None);
        }
        env.set_field(me, 0, env.string(0)[0])?;
        env.set_field(me, 1, env.function(0))?;
        env.set_field(me, 2, env.function(1))?;
        if cnt == 0.0 {
            env.call(3, &[ent(me), [env.function(2), 0, 0], arg(4.0)])?;
        } else {
            env.set_field(me, 1, env.function(4))?;
        }
        void(env)
    }),
};

/// `void(entity own) trigger_gravity_remove`: `own` back to its gravity
/// from before the zone (sent again to the clients first), its check
/// removed; a backtrace when the check is not its own.
pub(super) const TRIGGER_GRAVITY_REMOVE: Rule = Rule {
    function: "trigger_gravity_remove",
    cvar: "sv_rust_trigger_logic",
    code: 0x92e686f619e3b12c,
    parms: &[1],
    returns: 0,
    fields: &["trigger_gravity_check", "owner", "gravity"],
    globals: &[],
    calls: &["projectile_update", "remove", "backtrace"],
    strings: &["Removing a trigger_gravity_check with no valid owner"],
    run: RuleRun::Acts(|env, a| {
        const CHECK: usize = 0;
        const OWNER: usize = 1;
        const GRAVITY: usize = 2;
        let own = a[0][0];
        let check = env.field(own, CHECK)?;
        if env.field(check, OWNER)? == own {
            env.call(0, &[ent(own)])?;
            let check = env.field(own, CHECK)?;
            env.set_field(own, GRAVITY, env.field(check, GRAVITY)?)?;
            let check = env.field(own, CHECK)?;
            env.call(1, &[ent(check)])?;
        } else {
            env.call(2, &[env.string(0)])?;
        }
        env.set_field(own, CHECK, 0)?;
        void(env)
    }),
};

/// `void(void) trigger_gravity_check_think`: a gravity zone's check on
/// its owner: kept while touched (its count, 2, set again by each
/// touch, goes down by one a frame); at 0, its owner's gravity back
/// (or itself removed when no longer the owner's).
pub(super) const TRIGGER_GRAVITY_CHECK_THINK: Rule = Rule {
    function: "trigger_gravity_check_think",
    cvar: "sv_rust_trigger_logic",
    code: 0x288e66eaebe6fb4,
    parms: &[],
    returns: 0,
    fields: &["count", "owner", "trigger_gravity_check", "nextthink"],
    globals: &["self", "time"],
    calls: &["trigger_gravity_remove", "remove"],
    strings: &[],
    run: RuleRun::Acts(|env, _| {
        let me = env.global(0);
        if env.field_float(me, 0)? <= 0.0 {
            let owner = env.field(me, 1)?;
            if env.field(owner, 2)? == me {
                env.call(0, &[ent(owner)])?;
            } else {
                env.call(1, &[ent(me)])?;
            }
            return void(env);
        }
        env.set_field_float(me, 0, env.field_float(me, 0)? - 1.0)?;
        env.set_field(me, 3, env.global(1))?;
        void(env)
    }),
};

/// `void(void) trigger_gravity_use`: the zone switched on or off.
pub(super) const TRIGGER_GRAVITY_USE: Rule = Rule {
    function: "trigger_gravity_use",
    cvar: "sv_rust_trigger_logic",
    code: 0x6784570163ef873f,
    parms: &[],
    returns: 0,
    fields: &["state"],
    globals: &["self"],
    calls: &[],
    strings: &[],
    run: RuleRun::Acts(|env, _| {
        let me = env.global(0);
        let on = !env.field_true(me, 0)?;
        env.set_field_float(me, 0, flag(on))?;
        void(env)
    }),
};

/// `void(void) trigger_gravity_touch`: on (`state` exactly `TRUE`) and
/// really touched, the zone sets `other`'s gravity: its own, times
/// `other`'s, kept with a check entity that gives `other` its gravity
/// back once it leaves (a zone of a higher `cnt` replacing another's
/// check; the same zone only keeping its check on); with `spawnflags &
/// 1`, its own gravity for good. A change makes the zone's sound and is
/// sent to the clients.
pub(super) const TRIGGER_GRAVITY_TOUCH: Rule = Rule {
    function: "trigger_gravity_touch",
    cvar: "sv_rust_trigger_logic",
    code: 0xcfd29becfc21d6c0,
    parms: &[],
    returns: 0,
    fields: &["state", "gravity", "spawnflags", "noise", "trigger_gravity_check", "enemy", "count", "cnt", "owner", "think", "nextthink"],
    globals: &["self", "other", "time"],
    calls: &["trigger_exact_hit", "vm_sound", "projectile_update", "trigger_gravity_remove", "spawn", "trigger_gravity_check_think"],
    strings: &[],
    run: RuleRun::Acts(|env, _| {
        const STATE: usize = 0;
        const GRAVITY: usize = 1;
        const SPAWNFLAGS: usize = 2;
        const NOISE: usize = 3;
        const CHECK: usize = 4;
        const ENEMY: usize = 5;
        const COUNT: usize = 6;
        const CNT: usize = 7;
        const OWNER: usize = 8;
        const THINK: usize = 9;
        const NEXTTHINK: usize = 10;
        /// `CHAN_TRIGGER`.
        const CHAN_TRIGGER: f32 = 3.0;
        let me = env.global(0);
        // `TRUE`.
        if env.field_float(me, STATE)? != 1.0 {
            return void(env);
        }
        if !Vm::truth(env.call(0, &[])?[0]) {
            return void(env);
        }
        let me = env.global(0);
        let mut g = env.field_float(me, GRAVITY)?;
        if bitand(env.field_float(me, SPAWNFLAGS)?, 1) == 0.0 {
            let other = env.global(1);
            let check = env.field(other, CHECK)?;
            if check != 0 {
                if me == env.field(check, ENEMY)? {
                    env.set_field_float(check, COUNT, 2.0)?;
                    return void(env);
                }
                if env.field_float(me, CNT)? > env.field_float(env.field(check, ENEMY)?, CNT)? {
                    env.call(3, &[ent(other)])?;
                } else {
                    return void(env);
                }
            }
            let made = env.call(4, &[])?[0];
            let (me, other) = (env.global(0), env.global(1));
            env.set_field(other, CHECK, made)?;
            let check = env.field(other, CHECK)?;
            env.set_field(check, ENEMY, me)?;
            env.set_field(check, OWNER, other)?;
            env.set_field(check, GRAVITY, env.field(other, GRAVITY)?)?;
            env.set_field(check, THINK, env.function(5))?;
            env.set_field(check, NEXTTHINK, env.global(2))?;
            env.set_field_float(check, COUNT, 2.0)?;
            if env.field_true(other, GRAVITY)? {
                g *= env.field_float(other, GRAVITY)?;
            }
        }
        let (me, other) = (env.global(0), env.global(1));
        if env.field_float(other, GRAVITY)? != g {
            env.set_field_float(other, GRAVITY, g)?;
            let noise = env.field(me, NOISE)?;
            if !env.vm.string(noise as i32).is_empty() {
                env.call(1, &[ent(other), arg(CHAN_TRIGGER), [noise, 0, 0], arg(VOL_BASE), arg(ATTN_NORM)])?;
            }
            env.call(2, &[ent(env.global(1))])?;
        }
        void(env)
    }),
};

/// `void(void) spawnfunc_trigger_gravity`: a brush changing the gravity
/// of what touches it, on at first; when targeted, switched by use, off
/// at first with `spawnflags & 2`.
pub(super) const SPAWNFUNC_TRIGGER_GRAVITY: Rule = Rule {
    function: "spawnfunc_trigger_gravity",
    cvar: "sv_rust_trigger_logic",
    code: 0x643a0b0620769cd7,
    parms: &[],
    returns: 0,
    fields: &["touch", "noise", "state", "nottargeted", "targetname", "use", "spawnflags"],
    globals: &["self"],
    calls: &["trigger_solid_brush_init", "trigger_gravity_touch", "precache_sound", "trigger_gravity_use"],
    strings: &[],
    run: RuleRun::Acts(|env, _| {
        env.call(0, &[])?;
        let me = env.global(0);
        env.set_field(me, 0, env.function(1))?;
        let noise = env.field(me, 1)?;
        if !env.vm.string(noise as i32).is_empty() {
            env.call(2, &[[noise, 0, 0]])?;
        }
        let me = env.global(0);
        // `TRUE`.
        env.set_field_float(me, 2, 1.0)?;
        // `TARGET_IS_TARGETED`.
        if !env.field_true(me, 3)? && !env.vm.string(env.field(me, 4)? as i32).is_empty() {
            env.set_field(me, 5, env.function(3))?;
            if bitand(env.field_float(me, 6)?, 2) != 0.0 {
                // `FALSE`.
                env.set_field_float(me, 2, 0.0)?;
            }
        }
        void(env)
    }),
};

/// `void(void) spawnfunc_trigger_teleport`: a teleporter
/// (`teleport_setup`).
pub(super) const SPAWNFUNC_TRIGGER_TELEPORT: Rule = Rule {
    function: "spawnfunc_trigger_teleport",
    cvar: "sv_rust_trigger_logic",
    code: 0x256eb03e1f9cc85,
    parms: &[],
    returns: 0,
    fields: &[],
    globals: &[],
    calls: &["teleport_setup"],
    strings: &[],
    run: RuleRun::Acts(|env, _| {
        env.call(0, &[])?;
        void(env)
    }),
};

/// `float() trigger_swamp_physics_max_speed_mod`: in the chain of the
/// speed limits, a player still in its swamp (`swampslug`, really
/// touched) slowed by the swamp's `swamp_slowdown`, else out of it; times
/// the next link's limit.
pub(super) const TRIGGER_SWAMP_PHYSICS_MAX_SPEED_MOD: Rule = Rule {
    function: "trigger_swamp_physics_max_speed_mod",
    cvar: "sv_rust_trigger_logic",
    code: 0x98e4d8e1b091710a,
    parms: &[],
    returns: 1,
    fields: &["swampslug", "swamp_slowdown"],
    globals: &["self", "other", "trigger_swamp_physics_max_speed_mod_next"],
    calls: &["trigger_exact_hit"],
    strings: &[],
    run: RuleRun::Acts(|env, _| {
        let mut f = 1.0f32;
        let me = env.global(0);
        if env.field(me, 0)? != 0 {
            let (old_other, old_self) = (env.global(1), me);
            env.set_global(1, me);
            env.set_global(0, env.field(me, 0)?);
            if Vm::truth(env.call(0, &[])?[0]) {
                f = env.field_float(env.global(0), 1)?;
            } else {
                env.set_field(env.global(1), 0, 0)?;
            }
            env.set_global(1, old_other);
            env.set_global(0, old_self);
        }
        let next = env.global(2);
        let limit = f32::from_bits(env.call_function(next as usize, &[])?[0]);
        Ok(Some([(f * limit).to_bits(), 0, 0]))
    }),
};

/// `void(void) trigger_swamp_touch`: a living player really in the swamp
/// is slowed (its `swampslug`) and hurt by `dmg` (`DEATH_SLIME`) every
/// `swamp_interval` seconds.
pub(super) const TRIGGER_SWAMP_TOUCH: Rule = Rule {
    function: "trigger_swamp_touch",
    cvar: "sv_rust_trigger_logic",
    code: 0x844cecf8207c3715,
    parms: &[],
    returns: 0,
    fields: &["classname", "deadflag", "swamp_interval", "dmg", "origin", "swampslug"],
    globals: &["self", "other", "time", "DEATH_SLIME", "DEAD_NO"],
    calls: &["trigger_exact_hit", "damage"],
    strings: &[],
    run: RuleRun::Acts(|env, _| {
        let other = env.global(1);
        if !env.field_is(other, 0, b"player")? || env.field_float(other, 1)? != env.global_float(4) {
            return void(env);
        }
        if !Vm::truth(env.call(0, &[])?[0]) {
            return void(env);
        }
        let (me, other) = (env.global(0), env.global(1));
        if env.field_float(other, 2)? < env.global_float(2) {
            env.set_field_float(other, 2, env.global_float(2) + env.field_float(me, 2)?)?;
            let (dmg, origin) = (env.field_float(me, 3)?, env.field_vector(other, 4)?);
            env.call(1, &[ent(other), ent(me), ent(me), arg(dmg), [env.global(3), 0, 0], origin, [0, 0, 0]])?;
        }
        env.set_field(env.global(1), 5, env.global(0))?;
        void(env)
    }),
};

/// `void(void) spawnfunc_trigger_swamp`: a brush slowing (`swamp_slowdown`,
/// 0.5 by default) and hurting (`dmg`, 5, every `swamp_interval`, 1 s)
/// players; the first one hooks the swamps into the speed limits.
pub(super) const SPAWNFUNC_TRIGGER_SWAMP: Rule = Rule {
    function: "spawnfunc_trigger_swamp",
    cvar: "sv_rust_trigger_logic",
    code: 0x8be13f2bf9e8002c,
    parms: &[],
    returns: 0,
    fields: &["touch", "dmg", "swamp_interval", "swamp_slowdown"],
    globals: &["self", "trigger_swamp_init_done", "trigger_swamp_physics_max_speed_mod_next", "plugin_chain_physics_max_speed_mod"],
    calls: &["trigger_solid_brush_init", "trigger_swamp_touch", "trigger_swamp_physics_max_speed_mod"],
    strings: &[],
    run: RuleRun::Acts(|env, _| {
        env.call(0, &[])?;
        let me = env.global(0);
        env.set_field(me, 0, env.function(1))?;
        for (field, default) in [(1, 5.0), (2, 1.0), (3, 0.5)] {
            if env.field_float(me, field)? <= 0.0 {
                env.set_field_float(me, field, default)?;
            }
        }
        if !Vm::truth(env.global(1)) {
            env.set_global_float(1, 1.0);
            env.set_global(2, env.global(3));
            env.set_global(3, env.function(2));
        }
        void(env)
    }),
};

/// `void(void) trigger_door_check_use`: the doors it targets checked:
/// all (or, with `spawnflags & 2`, one) closed (`FUNC_STATE_BOTTOM`, 1,
/// with `spawnflags & 1`) or open (`FUNC_STATE_TOP`, 0); then it is on
/// (`state` `TOP`) and uses its targets but for its own `target`, kept
/// out during the use (its message, kills and delay only), else off.
pub(super) const TRIGGER_DOOR_CHECK_USE: Rule = Rule {
    function: "trigger_door_check_use",
    cvar: "sv_rust_trigger_logic",
    code: 0x752b51009928d4ca,
    parms: &[],
    returns: 0,
    fields: &["spawnflags", "target", "targetname", "state"],
    globals: &["self"],
    calls: &["find", "trigger_use_targets"],
    strings: &[""],
    run: RuleRun::Acts(|env, _| {
        const SPAWNFLAGS: usize = 0;
        const TARGET: usize = 1;
        const TARGETNAME: usize = 2;
        const STATE: usize = 3;
        let me = env.global(0);
        let wanted = if bitand(env.field_float(me, SPAWNFLAGS)?, 1) != 0.0 { 1.0 } else { 0.0 };
        let (mut total, mut correct) = (0.0f32, 0.0f32);
        let t = env.field(me, TARGET)?;
        let mut e = env.call(0, &[ent(0), [env.field_ofs(TARGETNAME), 0, 0], [t, 0, 0]])?[0];
        while e != 0 {
            total += 1.0;
            if env.field_float(e, STATE)? == wanted {
                correct += 1.0;
            }
            e = env.call(0, &[ent(e), [env.field_ofs(TARGETNAME), 0, 0], [t, 0, 0]])?[0];
        }
        let me = env.global(0);
        env.set_field(me, TARGET, env.string(0)[0])?;
        env.set_field_float(me, STATE, 1.0)?;
        let pass = if bitand(env.field_float(me, SPAWNFLAGS)?, 2) != 0.0 { correct > 0.0 } else { total == correct };
        if pass {
            env.call(1, &[])?;
            env.set_field_float(env.global(0), STATE, 0.0)?;
        }
        env.set_field(env.global(0), TARGET, t)?;
        void(env)
    }),
};

/// `void(void) spawnfunc_trigger_door_check`: checks doors when used.
pub(super) const SPAWNFUNC_TRIGGER_DOOR_CHECK: Rule = Rule {
    function: "spawnfunc_trigger_door_check",
    cvar: "sv_rust_trigger_logic",
    code: 0x41ed9bb743e5e78b,
    parms: &[],
    returns: 0,
    fields: &["use"],
    globals: &["self"],
    calls: &["trigger_door_check_use"],
    strings: &[],
    run: RuleRun::Acts(|env, _| {
        env.set_field(env.global(0), 0, env.function(0))?;
        void(env)
    }),
};

/// `void(void) trigger_relay_if_use`: its targets used when the cvars
/// named by `netname` and `message` have the same text (or, with
/// `spawnflags & 1`, different ones).
pub(super) const TRIGGER_RELAY_IF_USE: Rule = Rule {
    function: "trigger_relay_if_use",
    cvar: "sv_rust_trigger_logic",
    code: 0xb7fc6b2425789613,
    parms: &[],
    returns: 0,
    fields: &["netname", "message", "spawnflags"],
    globals: &["self"],
    calls: &["cvar_string", "trigger_use_targets"],
    strings: &[],
    run: RuleRun::Acts(|env, _| {
        let me = env.global(0);
        let a = env.call(0, &[[env.field(me, 0)?, 0, 0]])?[0];
        let me = env.global(0);
        let b = env.call(0, &[[env.field(me, 1)?, 0, 0]])?[0];
        let mut n = env.vm.string(a as i32) == env.vm.string(b as i32);
        if bitand(env.field_float(env.global(0), 2)?, 1) != 0.0 {
            n = !n;
        }
        if n {
            env.call(1, &[])?;
        }
        void(env)
    }),
};

/// `void(void) spawnfunc_trigger_relay_if`: a relay checking two cvars.
pub(super) const SPAWNFUNC_TRIGGER_RELAY_IF: Rule = Rule {
    function: "spawnfunc_trigger_relay_if",
    cvar: "sv_rust_trigger_logic",
    code: 0x969335bf5290821,
    parms: &[],
    returns: 0,
    fields: &["use"],
    globals: &["self"],
    calls: &["trigger_relay_if_use"],
    strings: &[],
    run: RuleRun::Acts(|env, _| {
        env.set_field(env.global(0), 0, env.function(0))?;
        void(env)
    }),
};

/// `void() trigger_dont_use_targets`: a relay switched off (by a
/// `trigger_disablerelay`) does nothing.
pub(super) const TRIGGER_DONT_USE_TARGETS: Rule = Rule {
    function: "trigger_dont_use_targets",
    cvar: "sv_rust_trigger_logic",
    code: 0x9e78edd730ae4354,
    parms: &[],
    returns: 0,
    fields: &[],
    globals: &[],
    calls: &[],
    strings: &[],
    run: RuleRun::Acts(|env, _| void(env)),
};

/// `void(entity s, float(entity, float, vector, string, entity) cback,
/// float recursive, float fdata, vector vdata, string sdata, entity
/// edata) trigger_for_each_target_recurse`: `cback` called on each entity
/// named by `s`'s `target` to `target4` not yet handled in this walk
/// (`targethandled`, the walk's `trigger_foreachtarget_callid`, at least
/// 1), until it returns true; with `recursive`, on their targets too.
pub(super) const TRIGGER_FOR_EACH_TARGET_RECURSE: Rule = Rule {
    function: "trigger_for_each_target_recurse",
    cvar: "sv_rust_trigger_logic",
    code: 0xc67a2460d1535270,
    parms: &[1, 1, 1, 1, 3, 1, 1],
    returns: 0,
    fields: &["target", "target2", "target3", "target4", "targetname", "targethandled"],
    globals: &["trigger_foreachtarget_callid"],
    calls: &["find", "trigger_for_each_target_recurse"],
    strings: &[],
    run: RuleRun::Acts(|env, a| {
        const TARGETNAME: usize = 4;
        const TARGETHANDLED: usize = 5;
        if env.global_float(0) < 1.0 {
            env.set_global_float(0, 1.0);
        }
        let (s, cback, recursive) = (a[0][0], a[1][0], a[2][0]);
        for field in 0..4 {
            let name = env.field(s, field)?;
            if env.vm.string(name as i32).is_empty() {
                continue;
            }
            let mut targ = 0;
            loop {
                targ = env.call(0, &[ent(targ), [env.field_ofs(TARGETNAME), 0, 0], [name, 0, 0]])?[0];
                if targ == 0 {
                    break;
                }
                if env.field_float(targ, TARGETHANDLED)? == env.global_float(0) {
                    continue;
                }
                if Vm::truth(env.call_function(cback as usize, &[ent(targ), a[3], a[4], a[5], a[6]])?[0]) {
                    return void(env);
                }
                env.set_field(targ, TARGETHANDLED, env.global(0))?;
                if Vm::truth(recursive) {
                    env.call(1, &[ent(targ), a[1], a[2], a[3], a[4], a[5], a[6]])?;
                }
            }
        }
        void(env)
    }),
};

/// `void(entity s, float(entity, float, vector, string, entity) cback,
/// float recursive, float fdata, vector vdata, string sdata, entity
/// edata) trigger_for_each_target`: a new walk of `s`'s targets.
pub(super) const TRIGGER_FOR_EACH_TARGET: Rule = Rule {
    function: "trigger_for_each_target",
    cvar: "sv_rust_trigger_logic",
    code: 0xfcaf66b2e324056e,
    parms: &[1, 1, 1, 1, 3, 1, 1],
    returns: 0,
    fields: &[],
    globals: &["trigger_foreachtarget_callid"],
    calls: &["trigger_for_each_target_recurse"],
    strings: &[],
    run: RuleRun::Acts(|env, a| {
        env.set_global_float(0, env.global_float(0) + 1.0);
        env.call(0, a)?;
        void(env)
    }),
};

/// `float(entity targ, float f, vector v, string s, entity e)
/// trigger_link_targets_add`: `targ` linked after the last one (through
/// the field `linktargets_fld`), or the first; `FALSE`, to go on.
pub(super) const TRIGGER_LINK_TARGETS_ADD: Rule = Rule {
    function: "trigger_link_targets_add",
    cvar: "sv_rust_trigger_logic",
    code: 0xb0734b9a763b8104,
    parms: &[1, 1, 3, 1, 1],
    returns: 1,
    fields: &[],
    globals: &["trigger_linktargets_ent", ".linktargets_fld", "trigger_linktargets_first"],
    calls: &[],
    strings: &[],
    run: RuleRun::Acts(|env, a| {
        let (targ, last) = (a[0][0], env.global(0));
        if last != 0 {
            env.set_field_by_ofs(last, env.global(1), targ)?;
        } else {
            env.set_global(2, targ);
        }
        env.set_global(0, targ);
        Ok(Some([0, 0, 0]))
    }),
};

/// `entity(entity ent, .entity fld, float recursive) trigger_link_targets`:
/// `ent`'s targets (and theirs, with `recursive`) chained through `fld`,
/// the last's `fld` cleared; the first of them, or `world`.
pub(super) const TRIGGER_LINK_TARGETS: Rule = Rule {
    function: "trigger_link_targets",
    cvar: "sv_rust_trigger_logic",
    code: 0x1cb75930e3cc2de3,
    parms: &[1, 1, 1],
    returns: 1,
    fields: &[],
    globals: &["trigger_linktargets_ent", "trigger_linktargets_first", ".linktargets_fld"],
    calls: &["trigger_for_each_target", "trigger_link_targets_add"],
    strings: &[],
    run: RuleRun::Acts(|env, a| {
        env.set_global(0, 0);
        env.set_global(1, 0);
        env.set_global(2, a[1][0]);
        let zero = [0, 0, 0];
        env.call(0, &[a[0], [env.function(1), 0, 0], a[2], zero, zero, zero, zero])?;
        let last = env.global(0);
        if last != 0 {
            env.set_field_by_ofs(last, a[1][0], 0)?;
        }
        Ok(Some([env.global(1), 0, 0]))
    }),
};

/// `void(void) statechain_push`: one level deeper in the state chains:
/// `statechain_next` the next of the 16 link fields
/// (`statechain_stack`); past 16, the QuakeC's error (left to it).
pub(super) const STATECHAIN_PUSH: Rule = Rule {
    function: "statechain_push",
    cvar: "sv_rust_trigger_logic",
    code: 0x4e209e84c2e30d3b,
    parms: &[],
    returns: 0,
    fields: &[],
    globals: &["statechain_stack_ptr", ".statechain_next"],
    calls: &["statechain_stack##GETFP"],
    strings: &[],
    run: RuleRun::Acts(|env, _| {
        if env.global_float(0) >= 16.0 {
            return Ok(None);
        }
        let fld = env.call(0, &[arg(env.global_float(0))])?[0];
        env.set_global(1, fld);
        env.set_global_float(0, env.global_float(0) + 1.0);
        void(env)
    }),
};

/// `void(void) statechain_pop`: one level back up; below 0, the
/// QuakeC's error (left to it).
pub(super) const STATECHAIN_POP: Rule = Rule {
    function: "statechain_pop",
    cvar: "sv_rust_trigger_logic",
    code: 0x1ebb0075171f6c6d,
    parms: &[],
    returns: 0,
    fields: &[],
    globals: &["statechain_stack_ptr", ".statechain_next"],
    calls: &["statechain_stack##GETFP"],
    strings: &[],
    run: RuleRun::Acts(|env, _| {
        if env.global_float(0) - 1.0 < 0.0 {
            return Ok(None);
        }
        env.set_global_float(0, env.global_float(0) - 1.0);
        let fld = env.call(0, &[arg(env.global_float(0))])?[0];
        env.set_global(1, fld);
        void(env)
    }),
};

/// `float(entity e) compute_state`: `e`'s state (its `statefunc`, run as
/// `e`).
pub(super) const COMPUTE_STATE: Rule = Rule {
    function: "compute_state",
    cvar: "sv_rust_trigger_logic",
    code: 0x75110b1e11c4fbfc,
    parms: &[1],
    returns: 1,
    fields: &["statefunc"],
    globals: &["self"],
    calls: &[],
    strings: &[],
    run: RuleRun::Acts(|env, a| {
        let (e, old) = (a[0][0], env.global(0));
        env.set_global(0, e);
        let f = env.field(e, 0)?;
        let r = env.call_function(f as usize, &[])?[0];
        env.set_global(0, old);
        Ok(Some([r, 0, 0]))
    }),
};

/// `float(entity e, .entity next) aggregate_and`: whether every entity of
/// the chain from `e` (through `next`) with a state is on.
pub(super) const AGGREGATE_AND: Rule = Rule {
    function: "aggregate_and",
    cvar: "sv_rust_trigger_logic",
    code: 0xaf9f39c86ca3f3d4,
    parms: &[1, 1],
    returns: 1,
    fields: &["statefunc"],
    globals: &[],
    calls: &["compute_state"],
    strings: &[],
    run: RuleRun::Acts(|env, a| aggregate(env, a[0][0], a[1][0], false)),
};

/// `float(entity e, .entity next) aggregate_or`: whether an entity of
/// the chain from `e` (through `next`) with a state is on.
pub(super) const AGGREGATE_OR: Rule = Rule {
    function: "aggregate_or",
    cvar: "sv_rust_trigger_logic",
    code: 0x612559296d244cf1,
    parms: &[1, 1],
    returns: 1,
    fields: &["statefunc"],
    globals: &[],
    calls: &["compute_state"],
    strings: &[],
    run: RuleRun::Acts(|env, a| aggregate(env, a[0][0], a[1][0], true)),
};

/// The chain from `e` through the field at `next` walked: `TRUE` (1) at
/// the first state that is `any` (on for an "or", off for an "and"
/// giving `FALSE`), else the other answer. `None` for a field past the
/// entities', where the QuakeC stops with its error.
fn aggregate(env: &mut RuleEnv, mut e: u32, next: u32, any: bool) -> anyhow::Result<Option<[u32; 3]>> {
    let answer = |b: bool| Ok(Some([flag(b).to_bits(), 0, 0]));
    loop {
        if env.field(e, 0)? != 0 && Vm::truth(env.call(0, &[ent(e)])?[0]) == any {
            return answer(any);
        }
        match env.field_by_ofs(e, next)? {
            // (A float's -0 ends it too, as in the QuakeC.)
            Some(n) if Vm::truth(n) => e = n,
            Some(_) => return answer(!any),
            None => return Ok(None),
        }
    }
}

/// `float(statefunc_aggr_t aggr) statefunc_aggregate_targets`: `self`'s
/// targets chained one level deeper (`statechain_push`), their states
/// joined by `aggr`.
pub(super) const STATEFUNC_AGGREGATE_TARGETS: Rule = Rule {
    function: "statefunc_aggregate_targets",
    cvar: "sv_rust_trigger_logic",
    code: 0x37370c824f8433b4,
    parms: &[1],
    returns: 1,
    fields: &[],
    globals: &["self", ".statechain_next"],
    calls: &["statechain_push", "trigger_link_targets", "statechain_pop"],
    strings: &[],
    run: RuleRun::Acts(|env, a| {
        env.call(0, &[])?;
        let first = env.call(1, &[ent(env.global(0)), [env.global(1), 0, 0], arg(0.0)])?[0];
        let s = env.call_function(a[0][0] as usize, &[ent(first), [env.global(1), 0, 0]])?[0];
        env.call(2, &[])?;
        Ok(Some([s, 0, 0]))
    }),
};

/// `float(void) statefunc_invertible`: the state (`statefunc2`), inverted
/// with `spawnflags & 1` (`TSTATE_NOT`).
pub(super) const STATEFUNC_INVERTIBLE: Rule = Rule {
    function: "statefunc_invertible",
    cvar: "sv_rust_trigger_logic",
    code: 0x7ded829275deb68f,
    parms: &[],
    returns: 1,
    fields: &["statefunc2", "spawnflags"],
    globals: &["self"],
    calls: &[],
    strings: &[],
    run: RuleRun::Acts(|env, _| {
        let f = env.field(env.global(0), 0)?;
        let s = env.call_function(f as usize, &[])?[0];
        if bitand(env.field_float(env.global(0), 1)?, 1) != 0.0 {
            return Ok(Some([flag(!Vm::truth(s)).to_bits(), 0, 0]));
        }
        Ok(Some([s, 0, 0]))
    }),
};

/// `float(void) statefunc_self`: its own `state`.
pub(super) const STATEFUNC_SELF: Rule = Rule {
    function: "statefunc_self",
    cvar: "sv_rust_trigger_logic",
    code: 0x57277061b1c5b7e2,
    parms: &[],
    returns: 1,
    fields: &["state"],
    globals: &["self"],
    calls: &[],
    strings: &[],
    run: RuleRun::Acts(|env, _| Ok(Some([env.field(env.global(0), 0)?, 0, 0]))),
};

/// `float(void) statefunc_or`: on when one of its targets is.
pub(super) const STATEFUNC_OR: Rule = Rule {
    function: "statefunc_or",
    cvar: "sv_rust_trigger_logic",
    code: 0x1170eee613a11d77,
    parms: &[],
    returns: 1,
    fields: &[],
    globals: &[],
    calls: &["statefunc_aggregate_targets", "aggregate_or"],
    strings: &[],
    run: RuleRun::Acts(|env, _| Ok(Some([env.call(0, &[[env.function(1), 0, 0]])?[0], 0, 0]))),
};

/// `float(void) statefunc_and`: on when all its targets are.
pub(super) const STATEFUNC_AND: Rule = Rule {
    function: "statefunc_and",
    cvar: "sv_rust_trigger_logic",
    code: 0x916cf58032d329a1,
    parms: &[],
    returns: 1,
    fields: &[],
    globals: &[],
    calls: &["statefunc_aggregate_targets", "aggregate_and"],
    strings: &[],
    run: RuleRun::Acts(|env, _| Ok(Some([env.call(0, &[[env.function(1), 0, 0]])?[0], 0, 0]))),
};

/// `void(void(void) reset_f, statefunc_t state_f) trigger_state_init`: a
/// state entity: its reset, its state (`state_f`, maybe inverted), used
/// for nothing (so the target walks see it).
pub(super) const TRIGGER_STATE_INIT: Rule = Rule {
    function: "trigger_state_init",
    cvar: "sv_rust_trigger_logic",
    code: 0x4c8e1ad05dceecd,
    parms: &[1, 1],
    returns: 0,
    fields: &["classname", "reset", "statefunc", "statefunc2", "use"],
    globals: &["self"],
    calls: &["statefunc_invertible", "stdproc_nothing"],
    strings: &["trigger_state"],
    run: RuleRun::Acts(|env, a| {
        let me = env.global(0);
        env.set_field(me, 0, env.string(0)[0])?;
        env.set_field(me, 1, a[0][0])?;
        env.set_field(me, 2, env.function(0))?;
        env.set_field(me, 3, a[1][0])?;
        env.set_field(me, 4, env.function(1))?;
        void(env)
    }),
};

/// `void(void) trigger_state_use`: the state switched; its targets used
/// when it goes on with `spawnflags & 2` (`TSTATE_USE_ON`) or off with
/// `spawnflags & 4` (`TSTATE_USE_OFF`).
pub(super) const TRIGGER_STATE_USE: Rule = Rule {
    function: "trigger_state_use",
    cvar: "sv_rust_trigger_logic",
    code: 0xbb6681385e91d26f,
    parms: &[],
    returns: 0,
    fields: &["state", "spawnflags"],
    globals: &["self"],
    calls: &["trigger_use_targets"],
    strings: &[],
    run: RuleRun::Acts(|env, _| {
        let me = env.global(0);
        let on = !env.field_true(me, 0)?;
        env.set_field_float(me, 0, flag(on))?;
        let flags = env.field_float(me, 1)?;
        if (on && bitand(flags, 2) != 0.0) || (!on && bitand(flags, 4) != 0.0) {
            env.call(0, &[])?;
        }
        void(env)
    }),
};

/// `void(void) spawnfunc_trigger_state`: a switch, its state its own
/// (`statefunc_self`, never inverted), on at first with `spawnflags & 1`
/// (`TSTATE_ENABLED`); spawned again at a reset.
pub(super) const SPAWNFUNC_TRIGGER_STATE: Rule = Rule {
    function: "spawnfunc_trigger_state",
    cvar: "sv_rust_trigger_logic",
    code: 0xba4507a3df59dd55,
    parms: &[],
    returns: 0,
    fields: &["statefunc", "statefunc2", "state", "spawnflags", "use"],
    globals: &["self"],
    calls: &["trigger_state_init", "spawnfunc_trigger_state", "statefunc_self", "trigger_state_use"],
    strings: &[],
    run: RuleRun::Acts(|env, _| {
        env.call(0, &[[env.function(1), 0, 0], [env.function(2), 0, 0]])?;
        let me = env.global(0);
        env.set_field(me, 0, env.field(me, 1)?)?;
        env.set_field_float(me, 2, bitand(env.field_float(me, 3)?, 1))?;
        env.set_field(me, 4, env.function(3))?;
        void(env)
    }),
};

/// A state entity of this state function (`trigger_state_init` with the
/// spawn function itself as the reset).
macro_rules! state_spawn {
    ($name:ident, $function:literal, $code:literal, $state:literal, $doc:literal) => {
        #[doc = $doc]
        pub(super) const $name: Rule = Rule {
            function: $function,
            cvar: "sv_rust_trigger_logic",
            code: $code,
            parms: &[],
            returns: 0,
            fields: &[],
            globals: &[],
            calls: &["trigger_state_init", $function, $state],
            strings: &[],
            run: RuleRun::Acts(|env, _| {
                env.call(0, &[[env.function(1), 0, 0], [env.function(2), 0, 0]])?;
                void(env)
            }),
        };
    };
}

state_spawn!(SPAWNFUNC_TRIGGER_STATE_AND, "spawnfunc_trigger_state_and", 0x4a40d208d80ffa40, "statefunc_and", "`void(void) spawnfunc_trigger_state_and`: on when all its targets are.");
state_spawn!(SPAWNFUNC_TRIGGER_STATE_OR, "spawnfunc_trigger_state_or", 0x194112a1b8d73ff0, "statefunc_or", "`void(void) spawnfunc_trigger_state_or`: on when one of its targets is.");
state_spawn!(
    SPAWNFUNC_TRIGGER_STATE_ACTIVATORALIVE,
    "spawnfunc_trigger_state_activatoralive",
    0xc610e8875dbbaaa8,
    "trigger_state_activatoralive_check",
    "`void(void) spawnfunc_trigger_state_activatoralive`: on while the activator lives."
);

/// `float(void) trigger_state_activatoralive_check`: whether the
/// activator lives (`deadflag` 0).
pub(super) const TRIGGER_STATE_ACTIVATORALIVE_CHECK: Rule = Rule {
    function: "trigger_state_activatoralive_check",
    cvar: "sv_rust_trigger_logic",
    code: 0xc74b1fedaa819ba3,
    parms: &[],
    returns: 1,
    fields: &["deadflag"],
    globals: &["activator"],
    calls: &[],
    strings: &[],
    run: RuleRun::Acts(|env, _| Ok(Some([flag(!env.field_true(env.global(0), 0)?).to_bits(), 0, 0]))),
};

/// `void(void) trigger_relay_ifstate_use`: its targets used when its
/// state entity (`enemy`) is on (off with `spawnflags & 1`).
pub(super) const TRIGGER_RELAY_IFSTATE_USE: Rule = Rule {
    function: "trigger_relay_ifstate_use",
    cvar: "sv_rust_trigger_logic",
    code: 0xe6704e3f05bcc263,
    parms: &[],
    returns: 0,
    fields: &["enemy", "spawnflags"],
    globals: &["self"],
    calls: &["compute_state", "trigger_use_targets"],
    strings: &[],
    run: RuleRun::Acts(|env, _| {
        let enemy = env.field(env.global(0), 0)?;
        let mut s = f32::from_bits(env.call(0, &[ent(enemy)])?[0]);
        if bitand(env.field_float(env.global(0), 1)?, 1) != 0.0 {
            s = flag(s == 0.0);
        }
        // "XXX: why is this necessary?": only a positive state passes.
        if s > 0.0 {
            env.call(1, &[])?;
        }
        void(env)
    }),
};

/// `void(void) trigger_relay_ifstate_init`: its state entity found: the
/// first named by its `killtarget` that has a state (its `killtarget`
/// then cleared, not to kill it); none, the QuakeC's error (left to it).
pub(super) const TRIGGER_RELAY_IFSTATE_INIT: Rule = Rule {
    function: "trigger_relay_ifstate_init",
    cvar: "sv_rust_trigger_logic",
    code: 0xb29bccf0a7f30166,
    parms: &[],
    returns: 0,
    fields: &["killtarget", "targetname", "statefunc", "enemy"],
    globals: &["self"],
    calls: &["find"],
    strings: &[],
    run: RuleRun::Acts(|env, _| {
        let mut e = 0;
        loop {
            let me = env.global(0);
            let name = env.field(me, 0)?;
            e = env.call(0, &[ent(e), [env.field_ofs(1), 0, 0], [name, 0, 0]])?[0];
            if e == 0 {
                break;
            }
            if env.field(e, 2)? != 0 {
                let me = env.global(0);
                env.set_field(me, 0, 0)?;
                env.set_field(me, 3, e)?;
                break;
            }
        }
        if env.field(env.global(0), 3)? == 0 {
            return Ok(None);
        }
        void(env)
    }),
};

/// `void(void) spawnfunc_trigger_relay_ifstate`: a relay passing on a
/// state, found once the entities find their targets
/// (`INITPRIO_FINDTARGET`, 4).
pub(super) const SPAWNFUNC_TRIGGER_RELAY_IFSTATE: Rule = Rule {
    function: "spawnfunc_trigger_relay_ifstate",
    cvar: "sv_rust_trigger_logic",
    code: 0x3a9258c2631c20d6,
    parms: &[],
    returns: 0,
    fields: &["classname", "use"],
    globals: &["self"],
    calls: &["trigger_relay_ifstate_use", "trigger_relay_ifstate_init", "entity_initialize"],
    strings: &["trigger_relay"],
    run: RuleRun::Acts(|env, _| {
        let me = env.global(0);
        env.set_field(me, 0, env.string(0)[0])?;
        env.set_field(me, 1, env.function(0))?;
        env.call(2, &[ent(me), [env.function(1), 0, 0], arg(4.0)])?;
        void(env)
    }),
};
