//! Frame animations (`server/anim.qc`): an entity's animation set and
//! run on each frame, for the players' bodies and weapons.

use crate::vm::{Rule, RuleEnv, RuleRun, Vm};
use rexuiz_game::quakec::{bitand, bound, max};

/// The animation's start, shifted a little into the past against
/// floating-point hiccups (seconds).
const START_SHIFT: f32 = 0.01;
/// The lowest frame rate a duration is computed with (frames a second).
const MIN_FRAMERATE: f32 = 0.00001;
/// `VM_EF_RESTARTANIM_BIT`: flipped to restart a one-frame (ZYM)
/// animation that is set again.
const EF_RESTARTANIM_BIT: i32 = 1 << 20;

/// `anim_set` (`server/anim.qc`): entity `e`'s animation set to `anim`
/// (first frame, number of frames, frames a second), looping or not,
/// holding the entity (`override`) or not, from its first frame at the
/// time (less `0.01` s). The same animation is set again only with
/// `restart`, a positive one flipping the restart bit of a one-frame
/// animation. Switched by `sv_rust_anim_set`.
pub(super) const ANIM_SET: Rule = Rule {
    function: "anim_set",
    cvar: "sv_rust_anim_set",
    code: 0xef6d56e8e5137fee,
    parms: &[1, 3, 1, 1, 1],
    returns: 0,
    fields: &[
        "animstate_startframe",
        "animstate_numframes",
        "animstate_framerate",
        "effects",
        "animstate_starttime",
        "animstate_endtime",
        "animstate_looping",
        "animstate_override",
        "frame",
    ],
    globals: &["time"],
    calls: &[],
    strings: &[],
    run: RuleRun::Acts(anim_set),
};

/// `void(entity e, vector anim, float looping, float override, float
/// restart)`. The animation and the flags are stored as passed, bit for
/// bit.
fn anim_set(env: &mut RuleEnv, a: &[[u32; 3]]) -> anyhow::Result<Option<[u32; 3]>> {
    const STARTFRAME: usize = 0;
    const NUMFRAMES: usize = 1;
    const FRAMERATE: usize = 2;
    const EFFECTS: usize = 3;
    const STARTTIME: usize = 4;
    const ENDTIME: usize = 5;
    const LOOPING: usize = 6;
    const OVERRIDE: usize = 7;
    const FRAME: usize = 8;
    const G_TIME: usize = 0;

    let e = a[0][0];
    let anim = a[1].map(f32::from_bits);
    if anim[0] == env.field_float(e, STARTFRAME)?
        && anim[1] == env.field_float(e, NUMFRAMES)?
        && anim[2] == env.field_float(e, FRAMERATE)?
    {
        let restart = a[4][0];
        if !Vm::truth(restart) {
            return Ok(Some([env.vm.globals[0]; 3]));
        }
        if f32::from_bits(restart) > 0.0 && anim[1] == 1.0 {
            // `BITXOR_ASSIGN`: `a + (bit - 2 * (a & bit))`.
            let effects = env.field_float(e, EFFECTS)?;
            let bit = EF_RESTARTANIM_BIT as f32;
            env.set_field_float(e, EFFECTS, effects + (bit - 2.0 * bitand(effects, EF_RESTARTANIM_BIT)))?;
        }
    }
    env.set_field(e, STARTFRAME, a[1][0])?;
    env.set_field(e, NUMFRAMES, a[1][1])?;
    env.set_field(e, FRAMERATE, a[1][2])?;
    env.set_field_float(e, STARTTIME, env.global_float(G_TIME) - START_SHIFT)?;
    let end = env.field_float(e, STARTTIME)? + env.field_float(e, NUMFRAMES)? / max(&[env.field_float(e, FRAMERATE)?, MIN_FRAMERATE]);
    env.set_field_float(e, ENDTIME, end)?;
    env.set_field(e, LOOPING, a[2][0])?;
    env.set_field(e, OVERRIDE, a[3][0])?;
    env.set_field(e, FRAME, env.field(e, STARTFRAME)?)?;
    Ok(Some([env.vm.globals[0]; 3]))
}

/// `anim_update` (`server/anim.qc`): entity `e`'s animation run on to
/// the time: once over, a looping one starts again where it ended and
/// the entity is no longer held; its frame the first plus the frames
/// gone by, up to its last. Switched by `sv_rust_anim_update`.
pub(super) const ANIM_UPDATE: Rule = Rule {
    function: "anim_update",
    cvar: "sv_rust_anim_update",
    code: 0xad453f8aaffd85cb,
    parms: &[1],
    returns: 0,
    fields: &["animstate_endtime", "animstate_looping", "animstate_starttime", "animstate_numframes", "animstate_framerate", "animstate_override", "frame", "animstate_startframe"],
    globals: &["time"],
    calls: &[],
    strings: &[],
    run: RuleRun::Acts(anim_update),
};

/// `void(entity e)`.
fn anim_update(env: &mut RuleEnv, a: &[[u32; 3]]) -> anyhow::Result<Option<[u32; 3]>> {
    const ENDTIME: usize = 0;
    const LOOPING: usize = 1;
    const STARTTIME: usize = 2;
    const NUMFRAMES: usize = 3;
    const FRAMERATE: usize = 4;
    const OVERRIDE: usize = 5;
    const FRAME: usize = 6;
    const STARTFRAME: usize = 7;
    const G_TIME: usize = 0;

    let e = a[0][0];
    let time = env.global_float(G_TIME);
    if time >= env.field_float(e, ENDTIME)? {
        if env.field_true(e, LOOPING)? {
            env.set_field(e, STARTTIME, env.field(e, ENDTIME)?)?;
            let end = env.field_float(e, STARTTIME)? + env.field_float(e, NUMFRAMES)? / max(&[env.field_float(e, FRAMERATE)?, MIN_FRAMERATE]);
            env.set_field_float(e, ENDTIME, end)?;
        }
        env.set_field_float(e, OVERRIDE, 0.0)?;
    }
    let first = env.field_float(e, STARTFRAME)?;
    let gone = (time - env.field_float(e, STARTTIME)?) * env.field_float(e, FRAMERATE)?;
    let last = env.field_float(e, NUMFRAMES)? - 1.0;
    env.set_field_float(e, FRAME, first + bound(0.0, gone, last))?;
    Ok(Some([env.vm.globals[0]; 3]))
}
