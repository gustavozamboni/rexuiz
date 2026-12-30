//! The spawn functions of hurt triggers, jump pads and teleporters
//! (`spawnfunc_trigger_hurt`, `spawnfunc_trigger_push` and
//! `trigger_push_init`, `teleport_setup`), each under its family's
//! switch: `sv_rust_trigger`, `sv_rust_jumppad`, `sv_rust_teleport`.
//!
//! `if (!self.message)` and `if not(self.noise)` test the string's
//! reference, as compiled (an empty but set string counts as set).

use super::{arg, ent};
use crate::vm::{Rule, RuleEnv, RuleRun, Vm};

fn done(env: &RuleEnv) -> anyhow::Result<Option<[u32; 3]>> {
    Ok(Some([env.vm.globals[0]; 3]))
}

/// `INITPRIO_FINDTARGET` (`server/entity.qh`).
const INITPRIO_FINDTARGET: f32 = 4.0;

/// `entity_initialize(self, <function>, INITPRIO_FINDTARGET)`.
fn find_target_later(env: &mut RuleEnv, initialize: usize, function: usize) -> anyhow::Result<()> {
    let me = env.global(0);
    let f = env.function(function);
    env.call(initialize, &[ent(me), [f, 0, 0], arg(INITPRIO_FINDTARGET)])?;
    Ok(())
}

pub(super) const SPAWNFUNC_TRIGGER_HURT: Rule = Rule {
    function: "spawnfunc_trigger_hurt",
    cvar: "sv_rust_trigger",
    code: 0x714f4219d7033017,
    parms: &[],
    returns: 0,
    fields: &["touch", "dmg", "message", "message2", "trigger_hurt_next"],
    globals: &["self", "entity_not_per_player", "trigger_hurt_first", "trigger_hurt_last", "g_trigger_hurt_interval"],
    calls: &["trigger_solid_brush_init", "trigger_hurt_touch", "cvar"],
    strings: &["was in the wrong place", "was thrown into a world of hurt by", "g_trigger_hurt_interval"],
    run: RuleRun::Acts(spawn_trigger_hurt),
};

/// `spawnfunc_trigger_hurt` (`server/trigger.qc`): one for all players,
/// a trigger's brush hurting what touches it (`trigger_hurt_touch`) by
/// `dmg` (1000 by default), its death messages by default; chained
/// after the others (`trigger_hurt_first`, `trigger_hurt_last`,
/// `trigger_hurt_next`); `g_trigger_hurt_interval` read.
fn spawn_trigger_hurt(env: &mut RuleEnv, _: &[[u32; 3]]) -> anyhow::Result<Option<[u32; 3]>> {
    const TOUCH: usize = 0;
    const DMG: usize = 1;
    const MESSAGE: usize = 2;
    const MESSAGE2: usize = 3;
    const NEXT: usize = 4;
    const G_SELF: usize = 0;
    const G_NOT_PER_PLAYER: usize = 1;
    const G_FIRST: usize = 2;
    const G_LAST: usize = 3;
    const G_INTERVAL: usize = 4;
    env.set_global_float(G_NOT_PER_PLAYER, 1.0);
    env.call(0, &[])?;
    let me = env.global(G_SELF);
    let touch = env.function(1);
    env.set_field(me, TOUCH, touch)?;
    if env.field_float(me, DMG)? == 0.0 {
        env.set_field_float(me, DMG, 1000.0)?;
    }
    for (k, s) in [(MESSAGE, 0), (MESSAGE2, 1)] {
        if !Vm::truth(env.field(me, k)?) {
            let text = env.string(s)[0];
            env.set_field(me, k, text)?;
        }
    }
    if env.global(G_FIRST) == 0 {
        env.set_global(G_FIRST, me);
    }
    let last = env.global(G_LAST);
    if last != 0 {
        env.set_field(last, NEXT, me)?;
    }
    let name = env.string(2);
    let interval = env.call(2, &[name])?[0];
    env.set_global(G_INTERVAL, interval);
    let me = env.global(G_SELF);
    env.set_global(G_LAST, me);
    done(env)
}

pub(super) const TRIGGER_PUSH_INIT: Rule = Rule {
    function: "trigger_push_init",
    cvar: "sv_rust_jumppad",
    code: 0x4fb6cde6b50ab238,
    parms: &[],
    returns: 0,
    fields: &[],
    globals: &[
        "trigger_push_init_done",
        "g_trigger_push_use_trigger_origin",
        "g_trigger_push_speed_factor",
        "g_trigger_push_speed_nodecrease",
        "g_trigger_push_skip_projectiles",
        "g_trigger_push_prediction",
    ],
    calls: &["cvar"],
    strings: &[
        "g_trigger_push_use_trigger_origin",
        "g_trigger_push_speed_factor",
        "g_trigger_push_speed_nodecrease",
        "g_trigger_push_skip_projectiles",
        "g_trigger_push_prediction",
    ],
    run: RuleRun::Acts(trigger_push_init),
};

/// `trigger_push_init` (`server/trigger_push.qc`): the first jump pad
/// reads the jump pads' settings into their globals, each of the same
/// name.
fn trigger_push_init(env: &mut RuleEnv, _: &[[u32; 3]]) -> anyhow::Result<Option<[u32; 3]>> {
    if env.global_true(0) {
        return done(env);
    }
    for k in 0..5 {
        let name = env.string(k);
        let v = env.call(0, &[name])?[0];
        env.set_global(k + 1, v);
    }
    env.set_global_float(0, 1.0);
    done(env)
}

pub(super) const SPAWNFUNC_TRIGGER_PUSH: Rule = Rule {
    function: "spawnfunc_trigger_push",
    cvar: "sv_rust_jumppad",
    code: 0xf5a6d62f7032eb9a,
    parms: &[],
    returns: 0,
    fields: &["speed", "use", "touch", "movedir", "noise"],
    globals: &["self", "entity_not_per_player", "g_trigger_push_speed_factor", "g_trigger_push_speed_nodecrease"],
    calls: &[
        "trigger_push_init",
        "entity_movedir_setup",
        "trigger_solid_brush_init",
        "trigger_push_use",
        "trigger_push_touch",
        "precache_sound",
        "entity_initialize",
        "trigger_push_findtarget",
    ],
    strings: &["misc/jumppad.wav"],
    run: RuleRun::Acts(spawn_trigger_push),
};

/// `spawnfunc_trigger_push` (`server/trigger_push.qc`): one for all
/// players; with a `speed`, its direction from its angles; a trigger's
/// brush, used and touched as a jump pad, `speed` 1000 by default, its
/// push `movedir * speed * g_trigger_push_speed_factor` (each component
/// in that order); `misc/jumppad.wav` unless it has a sound or pushes
/// add up (`g_trigger_push_speed_nodecrease`); its target found once
/// the map is spawned (`trigger_push_findtarget`).
fn spawn_trigger_push(env: &mut RuleEnv, _: &[[u32; 3]]) -> anyhow::Result<Option<[u32; 3]>> {
    const SPEED: usize = 0;
    const USE: usize = 1;
    const TOUCH: usize = 2;
    const MOVEDIR: usize = 3;
    const NOISE: usize = 4;
    const G_SELF: usize = 0;
    const G_NOT_PER_PLAYER: usize = 1;
    const G_FACTOR: usize = 2;
    const G_NODECREASE: usize = 3;
    env.set_global_float(G_NOT_PER_PLAYER, 1.0);
    env.call(0, &[])?;
    if env.field_float(env.global(G_SELF), SPEED)? != 0.0 {
        env.call(1, &[])?;
    }
    env.call(2, &[])?;
    let me = env.global(G_SELF);
    let (use_, touch) = (env.function(3), env.function(4));
    env.set_field(me, USE, use_)?;
    env.set_field(me, TOUCH, touch)?;
    if env.field_float(me, SPEED)? == 0.0 {
        env.set_field_float(me, SPEED, 1000.0)?;
    }
    let (speed, factor) = (env.field_float(me, SPEED)?, env.global_float(G_FACTOR));
    let push = env.field_vec(me, MOVEDIR)?.map(|c| c * speed * factor);
    env.set_field_vec(me, MOVEDIR, push)?;
    if !Vm::truth(env.field(me, NOISE)?) && !env.global_true(G_NODECREASE) {
        let sound = env.string(0)[0];
        env.set_field(me, NOISE, sound)?;
    }
    let noise = env.field(me, NOISE)?;
    env.call(5, &[[noise, 0, 0]])?;
    find_target_later(env, 6, 7)?;
    done(env)
}

pub(super) const TELEPORT_SETUP: Rule = Rule {
    function: "teleport_setup",
    cvar: "sv_rust_teleport",
    code: 0xcc222c4351f510c3,
    parms: &[],
    returns: 0,
    fields: &["angles", "use", "target"],
    globals: &["self"],
    calls: &["trigger_solid_brush_init", "teleport_use", "vm_objerror", "entity_initialize", "teleport_findtarget"],
    strings: &["Teleporter with no target"],
    run: RuleRun::Acts(teleport_setup),
};

/// `teleport_setup` (`server/teleport.qc`), a teleporter's spawn: no
/// angles, a trigger's brush, used by `teleport_use`; without a target
/// it is aborted (`entity_abort`), else its destinations are found
/// once the map is spawned (`teleport_findtarget`).
fn teleport_setup(env: &mut RuleEnv, _: &[[u32; 3]]) -> anyhow::Result<Option<[u32; 3]>> {
    const ANGLES: usize = 0;
    const USE: usize = 1;
    const TARGET: usize = 2;
    let me = env.global(0);
    env.set_field_vec(me, ANGLES, [0.0; 3])?;
    env.call(0, &[])?;
    let me = env.global(0);
    let use_ = env.function(1);
    env.set_field(me, USE, use_)?;
    if env.vm.string(env.field(me, TARGET)? as i32).is_empty() {
        let text = env.string(0);
        env.call(2, &[text])?;
        return done(env);
    }
    find_target_later(env, 3, 4)?;
    done(env)
}

pub(super) const SPAWNFUNC_TARGET_SPEAKER: Rule = Rule {
    function: "spawnfunc_target_speaker",
    cvar: "sv_rust_trigger",
    code: 0x427e92917edbb636,
    parms: &[],
    returns: 0,
    fields: &["noise", "nottargeted", "targetname", "atten", "volume", "use", "origin"],
    globals: &["self", "entity_not_per_player"],
    calls: &["precache_sound", "target_speaker_use", "ambientsound"],
    strings: &[],
    run: RuleRun::Acts(spawn_target_speaker),
};

/// `spawnfunc_target_speaker` (`server/target.qc`): one for all
/// players, its sound loaded if set. Targeted (`TARGET_IS_TARGETED`), it
/// plays when used (`target_speaker_use`), falling off as `ATTN_NORM`
/// by default; else it loops where it stands (`ambientsound`), as
/// `ATTN_STATIC` by default, at `VOL_BASE * volume`. A negative `atten`
/// is 0 (heard everywhere); `volume` 1 by default.
fn spawn_target_speaker(env: &mut RuleEnv, _: &[[u32; 3]]) -> anyhow::Result<Option<[u32; 3]>> {
    const NOISE: usize = 0;
    const NOTTARGETED: usize = 1;
    const TARGETNAME: usize = 2;
    const ATTEN: usize = 3;
    const VOLUME: usize = 4;
    const USE: usize = 5;
    const ORIGIN: usize = 6;
    /// `ATTN_NORM`, `ATTN_STATIC`, `VOL_BASE` (`client-server/sound.qh`).
    const ATTN_NORM: f32 = 0.5;
    const ATTN_STATIC: f32 = 3.0;
    const VOL_BASE: f32 = 0.7;
    env.set_global_float(1, 1.0);
    let me = env.global(0);
    let noise = env.field(me, NOISE)?;
    if Vm::truth(noise) {
        env.call(0, &[[noise, 0, 0]])?;
    }
    let me = env.global(0);
    let targeted = !env.field_true(me, NOTTARGETED)? && !env.vm.string(env.field(me, TARGETNAME)? as i32).is_empty();
    let atten = env.field_float(me, ATTEN)?;
    if atten == 0.0 {
        env.set_field_float(me, ATTEN, if targeted { ATTN_NORM } else { ATTN_STATIC })?;
    } else if atten < 0.0 {
        env.set_field_float(me, ATTEN, 0.0)?;
    }
    if env.field_float(me, VOLUME)? == 0.0 {
        env.set_field_float(me, VOLUME, 1.0)?;
    }
    if targeted {
        let f = env.function(1);
        env.set_field(me, USE, f)?;
    } else {
        let (at, noise) = (env.field_vector(me, ORIGIN)?, env.field(me, NOISE)?);
        let (volume, atten) = (VOL_BASE * env.field_float(me, VOLUME)?, env.field(me, ATTEN)?);
        env.call(2, &[at, [noise, 0, 0], arg(volume), [atten, 0, 0]])?;
    }
    done(env)
}
