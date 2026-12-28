//! The bots' aim (`server/bot/aim.qc`). It acts, so the lockstep games
//! check it.

use super::float;
use crate::vm::{Rule, RuleEnv, RuleRun, Vm};
use rexuiz_assets::math;
use rexuiz_game::quakec::{add, bitand, bound, dot, max, scale, sub, vlen};

/// `1 / 360` as FTEQCC folds `x / 360` into `x * (1 / 360)`.
const INV_360: f32 = 1.0 / 360.0;
/// `3.14159265358979323846 / 180`, folded by FTEQCC.
const DEG_TO_RAD: f32 = (std::f64::consts::PI / 180.0) as f32;

/// QuakeC's `/`: 0 for a division by 0, as the VM gives.
fn div(a: f32, b: f32) -> f32 {
    if b != 0.0 { a / b } else { 0.0 }
}

/// An angle brought into `[0, 360)` as the QuakeC writes it:
/// `a - floor(a / 360) * 360`.
fn wrap(a: f32) -> f32 {
    a - (a * INV_360).floor() * 360.0
}

/// A yaw turn brought into `[-180, 180)`.
fn turn(a: f32) -> f32 {
    let a = wrap(a);
    if a >= 180.0 { a - 360.0 } else { a }
}

/// `bot_aim_dir` (`server/bot/aim.qc`): a bot turns its view towards
/// direction `v` the way a player moves a mouse, its skill
/// (`bot_skill10` and the per-bot `bot_*skill` globals) setting the
/// error it makes, how it anticipates (five chained filters mixed by
/// `bot_ai_aimskill_order_*`), how often it rethinks and how fast it
/// turns; it fires when its view is within `maxfiredeviation` degrees
/// of `v` (and the target near enough, or by chance). Whether it fires.
/// Switched by `sv_rust_bot_aim`.
pub(super) const BOT_AIM_DIR: Rule = Rule {
    function: "bot_aim_dir",
    cvar: "sv_rust_bot_aim",
    code: 0xc09a22ad1ebf90f7,
    parms: &[3, 1],
    returns: 1,
    fields: &[
        "v_angle",
        "bot_mouseaim",
        "bot_badaimtime",
        "bot_badaimoffset",
        "bot_olddesiredang",
        "bot_prevaimtime",
        "bot_1st_order_aimfilter",
        "bot_2nd_order_aimfilter",
        "bot_3th_order_aimfilter",
        "bot_4th_order_aimfilter",
        "bot_5th_order_aimfilter",
        "bot_aimthinktime",
        "origin",
        "view_ofs",
        "bot_firetimer",
    ],
    globals: &[
        "self",
        "g_sideview",
        "time",
        "bot_skill10",
        "bot_offsetskill",
        "bot_ai_aimskill_offset",
        "bot_ai_aimskill_order_filter_1st",
        "bot_ai_aimskill_order_filter_2nd",
        "bot_ai_aimskill_order_filter_3th",
        "bot_ai_aimskill_order_filter_4th",
        "bot_ai_aimskill_order_filter_5th",
        "bot_aimskill",
        "bot_ai_aimskill_order_mix_1st",
        "bot_ai_aimskill_order_mix_2nd",
        "bot_ai_aimskill_order_mix_3th",
        "bot_ai_aimskill_order_mix_4th",
        "bot_ai_aimskill_order_mix_5th",
        "bot_thinkskill",
        "bot_ai_aimskill_think",
        "bot_ai_aimskill_fixedrate",
        "bot_ai_aimskill_blendrate",
        "bot_mouseskill",
        "bot_ai_aimskill_mouse",
        "v_forward",
        "v_right",
        "v_up",
        "shotorg",
        "shotdir",
        "trace_endpos",
        "bot_aggresskill",
        "g_topview",
    ],
    calls: &["random", "randomvec"],
    strings: &[],
    run: RuleRun::Acts(bot_aim_dir),
};

/// `float(vector v, float maxfiredeviation)`. The builtins it uses are
/// done here as the server's own do them (`rexuiz_assets::math`,
/// `rexuiz_game::quakec`, `f32`'s), but for the random numbers, drawn
/// from the server in the QuakeC's order.
fn bot_aim_dir(env: &mut RuleEnv, a: &[[u32; 3]]) -> anyhow::Result<Option<[u32; 3]>> {
    // Fields.
    const V_ANGLE: usize = 0;
    const MOUSEAIM: usize = 1;
    const BADAIMTIME: usize = 2;
    const BADAIMOFFSET: usize = 3;
    const OLDDESIREDANG: usize = 4;
    const PREVAIMTIME: usize = 5;
    /// The five aim filters, 1st to 5th.
    const FILTERS: [usize; 5] = [6, 7, 8, 9, 10];
    const AIMTHINKTIME: usize = 11;
    const ORIGIN: usize = 12;
    const VIEW_OFS: usize = 13;
    const FIRETIMER: usize = 14;
    // Globals.
    const G_SELF: usize = 0;
    const G_SIDEVIEW: usize = 1;
    const G_TIME: usize = 2;
    const G_SKILL10: usize = 3;
    const G_OFFSETSKILL: usize = 4;
    const G_AIM_OFFSET: usize = 5;
    /// `bot_ai_aimskill_order_filter_1st` to `_5th`.
    const G_FILTER: [usize; 5] = [6, 7, 8, 9, 10];
    const G_AIMSKILL: usize = 11;
    /// `bot_ai_aimskill_order_mix_1st` to `_5th`.
    const G_MIX: [usize; 5] = [12, 13, 14, 15, 16];
    const G_THINKSKILL: usize = 17;
    const G_AIM_THINK: usize = 18;
    const G_FIXEDRATE: usize = 19;
    const G_BLENDRATE: usize = 20;
    const G_MOUSESKILL: usize = 21;
    const G_AIM_MOUSE: usize = 22;
    const G_V_FORWARD: usize = 23;
    const G_V_RIGHT: usize = 24;
    const G_V_UP: usize = 25;
    const G_SHOTORG: usize = 26;
    const G_SHOTDIR: usize = 27;
    const G_TRACE_ENDPOS: usize = 28;
    const G_AGGRESSKILL: usize = 29;
    const G_TOPVIEW: usize = 30;
    // Functions.
    const F_RANDOM: usize = 0;
    const F_RANDOMVEC: usize = 1;
    let v_in = a[0].map(f32::from_bits);
    let maxfiredeviation = f32::from_bits(a[1][0]);
    let me = env.global(G_SELF);
    let g = |env: &RuleEnv, k: usize| env.global_float(k);
    let random = |env: &mut RuleEnv| -> anyhow::Result<f32> { Ok(f32::from_bits(env.call(F_RANDOM, &[])?[0])) };
    let now = g(env, G_TIME);
    let skill = g(env, G_SKILL10);

    // A sane view first.
    let mut view = env.field_vec(me, V_ANGLE)?;
    if env.global_true(G_SIDEVIEW) {
        let yaw = if v_in[0] >= 0.0 { 0.0 } else { 180.0 };
        view[1] = yaw;
        let mut mouse = env.field_vec(me, MOUSEAIM)?;
        mouse[1] = yaw;
        env.set_field_vec(me, MOUSEAIM, mouse)?;
    }
    view[1] = wrap(view[1]);
    view[2] = 0.0;
    env.set_field_vec(me, V_ANGLE, view)?;
    // The angles wanted, a bad aim's error drawn now and then.
    let v = math::normalize(v_in);
    let badaimtime = env.field_float(me, BADAIMTIME)?;
    if now >= badaimtime {
        env.set_field_float(me, BADAIMTIME, max(&[badaimtime + 0.3, now]))?;
        let r = env.call(F_RANDOMVEC, &[])?.map(f32::from_bits);
        let size = bound(0.0, 5.0 - 0.5 * (skill + g(env, G_OFFSETSKILL)), 5.0);
        env.set_field_vec(me, BADAIMOFFSET, scale(scale(r, size), g(env, G_AIM_OFFSET)))?;
    }
    let mut desired = add(math::vectors_angles(v, None), env.field_vec(me, BADAIMOFFSET)?);
    if desired[0] >= 180.0 {
        desired[0] -= 360.0;
    }
    desired[0] = bound(-90.0, 0.0 - desired[0], 90.0);
    desired[2] = view[2];
    let mut diff = sub(desired, env.field_vec(me, OLDDESIREDANG)?);
    diff[1] = turn(diff[1]);
    env.set_field_vec(me, OLDDESIREDANG, desired)?;
    let delta_t = max(&[0.1, now - env.field_float(me, PREVAIMTIME)?]);
    env.set_field_float(me, PREVAIMTIME, now)?;
    // Anticipation: five filters, each following the one before.
    let mut follow = scale(diff, div(1.0, delta_t));
    for (k, gk) in FILTERS.into_iter().zip(G_FILTER) {
        let filter = env.field_vec(me, k)?;
        let next = add(filter, scale(sub(follow, filter), bound(0.0, g(env, gk), 1.0)));
        env.set_field_vec(me, k, next)?;
        follow = next;
    }
    let blend = bound(0.0, skill + g(env, G_AIMSKILL), 10.0) * 0.1;
    let mut mix = scale(env.field_vec(me, FILTERS[0])?, g(env, G_MIX[0]));
    for (k, gk) in FILTERS.into_iter().zip(G_MIX).skip(1) {
        mix = add(mix, scale(env.field_vec(me, k)?, g(env, gk)));
    }
    desired = add(desired, scale(mix, blend));
    // The mouse: rethought now and then, a little off.
    let mut diff = sub(desired, env.field_vec(me, MOUSEAIM)?);
    diff[1] = turn(diff[1]);
    let aimthinktime = env.field_float(me, AIMTHINKTIME)?;
    if now >= aimthinktime {
        let thinkskill = skill + g(env, G_THINKSKILL);
        env.set_field_float(me, AIMTHINKTIME, max(&[aimthinktime + 0.5 - 0.05 * thinkskill, now]))?;
        let mouse = env.field_vec(me, MOUSEAIM)?;
        let off = random(env)? * 0.1;
        let k = 1.0 - off * bound(1.0, 10.0 - (skill + g(env, G_THINKSKILL)), 10.0);
        env.set_field_vec(me, MOUSEAIM, add(mouse, scale(diff, k)))?;
    }
    let mut diff = sub(env.field_vec(me, MOUSEAIM)?, desired);
    diff[1] = turn(diff[1]);
    desired = add(desired, scale(diff, bound(0.0, g(env, G_AIM_THINK), 1.0)));
    // The turn.
    let view = env.field_vec(me, V_ANGLE)?;
    let mut diff = sub(desired, view);
    diff[1] = turn(diff[1]);
    let dist = vlen(diff);
    let fixedrate = div(g(env, G_FIXEDRATE), bound(1.0, dist, 1000.0));
    let r = max(&[fixedrate, g(env, G_BLENDRATE)]);
    let rate = r * delta_t;
    let speed = 2.0 + (skill + g(env, G_MOUSESKILL)).powf(3.0) * 0.005;
    let jitter = speed - random(env)?;
    let view = add(view, scale(diff, bound(delta_t, rate * jitter, 1.0)));
    let mouse = g(env, G_AIM_MOUSE);
    let mut view = add(scale(view, bound(0.0, mouse, 1.0)), scale(desired, bound(0.0, 1.0 - mouse, 1.0)));
    view[2] = 0.0;
    view[1] = wrap(view[1]);
    env.set_field_vec(me, V_ANGLE, view)?;
    // `makevectors(self.v_angle)`, then the shot's origin and direction.
    let [forward, right, up] = math::angle_vectors(view);
    env.set_global_vec(G_V_FORWARD, forward);
    env.set_global_vec(G_V_RIGHT, right);
    env.set_global_vec(G_V_UP, up);
    let shotorg = add(env.field_vec(me, ORIGIN)?, env.field_vec(me, VIEW_OFS)?);
    env.set_global_vec(G_SHOTORG, shotorg);
    env.set_global_vec(G_SHOTDIR, forward);
    // Fire when aimed well enough, at a near target or by chance.
    if dot(math::normalize(v), forward) >= (maxfiredeviation * DEG_TO_RAD).cos() {
        let aggression = skill + g(env, G_AGGRESSKILL);
        let near = vlen(sub(env.global_vec(G_TRACE_ENDPOS), shotorg)) < 500.0 + 500.0 * bound(0.0, aggression, 10.0);
        let fire = near || {
            let r1 = random(env)?;
            let r2 = random(env)?;
            r1 * r2 > bound(0.0, aggression * 0.05, 1.0)
        };
        if fire {
            env.set_field_float(me, FIRETIMER, now + bound(0.1, 0.5 - aggression * 0.05, 0.5))?;
        }
    }
    if env.global_true(G_TOPVIEW) {
        let mut view = env.field_vec(me, V_ANGLE)?;
        view[0] = 0.0;
        env.set_field_vec(me, V_ANGLE, view)?;
        let mut mouse = env.field_vec(me, MOUSEAIM)?;
        mouse[0] = 0.0;
        env.set_field_vec(me, MOUSEAIM, mouse)?;
    }
    Ok(float(if now < env.field_float(me, FIRETIMER)? { 1.0 } else { 0.0 }))
}

/// `bot_aim` (`server/bot/aim.qc`): a bot aims its weapon at its target
/// (`bot_aimtarg`, seen at `bot_aimtargorigin` moving at
/// `bot_aimtargvelocity`), leading it by the shot's flight time, and
/// says whether to fire: within a tolerance that narrows with the
/// distance and the skill, and not when a teammate or another target it
/// should not attack is in the way. A shot with gravity aims along the
/// trajectory `bot_aim_findtrajectorywithleading` finds. Switched by
/// `sv_rust_bot_aim`, with [`BOT_AIM_DIR`].
pub(super) const BOT_AIM: Rule = Rule {
    function: "bot_aim",
    cvar: "sv_rust_bot_aim",
    code: 0xd4386ea108a4a989,
    parms: &[1, 1, 1, 1],
    returns: 1,
    fields: &["v_angle", "origin", "view_ofs", "bot_aimtargorigin", "bot_aimtargvelocity", "bot_aimlatency", "bot_aimtarg", "takedamage", "enemy"],
    globals: &[
        "self",
        "g_weaponspeedfactor",
        "v_forward",
        "v_right",
        "v_up",
        "shotorg",
        "shotdir",
        "skill",
        "bot_ai_aimskill_firetolerance_distdegrees",
        "bot_ai_aimskill_firetolerance_maxdegrees",
        "bot_ai_aimskill_firetolerance_mindegrees",
        "findtrajectory_velocity",
        "trace_ent",
        "trace_fraction",
    ],
    calls: &["bot_aim_findtrajectorywithleading", "bot_aim_dir", "vm_traceline", "bot_aim_shouldattack"],
    strings: &[],
    run: RuleRun::Acts(bot_aim),
};

/// `float(float shotspeed, float shotspeedupward, float maxshottime,
/// float applygravity)`, with `bot_aim_shotlead` inlined.
fn bot_aim(env: &mut RuleEnv, a: &[[u32; 3]]) -> anyhow::Result<Option<[u32; 3]>> {
    // Fields.
    const V_ANGLE: usize = 0;
    const ORIGIN: usize = 1;
    const VIEW_OFS: usize = 2;
    const TARGORIGIN: usize = 3;
    const TARGVELOCITY: usize = 4;
    const LATENCY: usize = 5;
    const AIMTARG: usize = 6;
    const TAKEDAMAGE: usize = 7;
    const ENEMY: usize = 8;
    // Globals.
    const G_SELF: usize = 0;
    const G_SPEEDFACTOR: usize = 1;
    const G_V_FORWARD: usize = 2;
    const G_V_RIGHT: usize = 3;
    const G_V_UP: usize = 4;
    const G_SHOTORG: usize = 5;
    const G_SHOTDIR: usize = 6;
    const G_SKILL: usize = 7;
    const G_DISTDEGREES: usize = 8;
    const G_MAXDEGREES: usize = 9;
    const G_MINDEGREES: usize = 10;
    const G_TRAJECTORY: usize = 11;
    const G_TRACE_ENT: usize = 12;
    const G_TRACE_FRACTION: usize = 13;
    // Functions.
    const F_TRAJECTORY: usize = 0;
    const F_AIM_DIR: usize = 1;
    const F_TRACELINE: usize = 2;
    const F_SHOULDATTACK: usize = 3;
    let vec = |v: [f32; 3]| v.map(f32::to_bits);
    let fl = |x: f32| [x.to_bits(), 0, 0];
    let [shotspeed, shotspeedupward, maxshottime] = [0, 1, 2].map(|i| f32::from_bits(a[i][0]));
    let applygravity = a[3][0];
    let factor = env.global_float(G_SPEEDFACTOR);
    let mut shotspeed = shotspeed * factor;
    let shotspeedupward = shotspeedupward * factor;
    if !Vm::truth(shotspeed.to_bits()) {
        shotspeed = 1000000.0;
    }
    let maxshottime = if Vm::truth(maxshottime.to_bits()) { maxshottime } else { 1.0 };
    // `makevectors(self.v_angle)`, then the shot's origin and direction.
    let me = env.global(G_SELF);
    let [forward, right, up] = math::angle_vectors(env.field_vec(me, V_ANGLE)?);
    env.set_global_vec(G_V_FORWARD, forward);
    env.set_global_vec(G_V_RIGHT, right);
    env.set_global_vec(G_V_UP, up);
    let me = env.global(G_SELF);
    let shotorg = add(env.field_vec(me, ORIGIN)?, env.field_vec(me, VIEW_OFS)?);
    env.set_global_vec(G_SHOTORG, shotorg);
    env.set_global_vec(G_SHOTDIR, forward);
    // `bot_aim_shotlead`: where the target will be when the shot gets there.
    let me = env.global(G_SELF);
    let (targorigin, targvelocity) = (env.field_vec(me, TARGORIGIN)?, env.field_vec(me, TARGVELOCITY)?);
    let delay = env.field_float(me, LATENCY)? + div(vlen(sub(targorigin, shotorg)), shotspeed);
    let lead = add(targorigin, scale(targvelocity, delay));
    // The tolerance, in degrees: narrower far away and with skill.
    let skilled = bound(0.0, env.global_float(G_SKILL), 10000.0).sqrt() * 0.3;
    let ratio = div(skilled * (vlen(sub(lead, shotorg)) - 100.0), env.global_float(G_DISTDEGREES));
    let ratio = bound(0.0, ratio, 1.0);
    let (most, least) = (env.global_float(G_MAXDEGREES), env.global_float(G_MINDEGREES));
    let tolerance = (most - least) * (1.0 - ratio) + least;
    let fire;
    let me = env.global(G_SELF);
    if Vm::truth(applygravity) && Vm::truth(env.field(me, AIMTARG)?) {
        let target = env.field(me, AIMTARG)?;
        let zero = vec([0.0; 3]);
        let found = env.call(F_TRAJECTORY, &[vec(shotorg), zero, zero, [target, 0, 0], fl(shotspeed), fl(shotspeedupward), fl(maxshottime), fl(0.0), [env.global(G_SELF), 0, 0]])?;
        if !Vm::truth(found[0]) {
            return Ok(float(0.0));
        }
        let velocity = sub(env.global_vec(G_TRAJECTORY), scale([0.0, 0.0, 1.0], shotspeedupward));
        fire = f32::from_bits(env.call(F_AIM_DIR, &[vec(velocity), fl(tolerance)])?[0]);
    } else {
        fire = f32::from_bits(env.call(F_AIM_DIR, &[vec(sub(lead, shotorg)), fl(tolerance)])?[0]);
        // Not through what it should not attack.
        // `bot_aim_dir` set the shot's origin and direction again.
        let shotorg = env.global_vec(G_SHOTORG);
        let ahead = add(shotorg, scale(env.global_vec(G_SHOTDIR), 10000.0));
        env.call(F_TRACELINE, &[vec(shotorg), vec(ahead), fl(0.0), [env.global(G_SELF), 0, 0]])?;
        let hit = env.global(G_TRACE_ENT);
        if env.field_true(hit, TAKEDAMAGE)? && env.global_float(G_TRACE_FRACTION) < 1.0 && !Vm::truth(env.call(F_SHOULDATTACK, &[[env.global(G_TRACE_ENT), 0, 0]])?[0]) {
            return Ok(float(0.0));
        }
        let me = env.global(G_SELF);
        let target = env.field_vec(me, TARGORIGIN)?;
        let shotorg = env.global_vec(G_SHOTORG);
        env.call(F_TRACELINE, &[vec(shotorg), vec(target), fl(0.0), [env.global(G_SELF), 0, 0]])?;
        if env.global_float(G_TRACE_FRACTION) < 1.0
            && env.global(G_TRACE_ENT) != env.field(env.global(G_SELF), ENEMY)?
            && !Vm::truth(env.call(F_SHOULDATTACK, &[[env.global(G_TRACE_ENT), 0, 0]])?[0])
        {
            return Ok(float(0.0));
        }
    }
    if tolerance > maxshottime * shotspeed {
        return Ok(float(0.0));
    }
    Ok(float(fire))
}

/// `bot_aim_shouldattack` (`server/bot/aim.qc`): whether a bot should
/// attack entity `e`: not itself, nor a teammate (nor one without a team
/// in team games), nor a bot when `bot_ignore_bots` (outside them); and
/// only what takes damage, lives, is not chatting, is visible enough to
/// it (`player_alpha` 0.2 at least) and is not `FLAG_NOTARGET`. Switched
/// by `sv_rust_bot_aim`.
pub(super) const BOT_AIM_SHOULDATTACK: Rule = Rule {
    function: "bot_aim_shouldattack",
    cvar: "sv_rust_bot_aim",
    code: 0x45d5abf6d60d7024,
    parms: &[1],
    returns: 1,
    fields: &["team", "takedamage", "deadflag", "buttonchat", "flags"],
    globals: &["self", "team_teams", "bot_ignore_bots"],
    calls: &["clienttype", "player_alpha"],
    strings: &[],
    run: RuleRun::Acts(bot_aim_shouldattack),
};

/// `float(entity e)`.
fn bot_aim_shouldattack(env: &mut RuleEnv, a: &[[u32; 3]]) -> anyhow::Result<Option<[u32; 3]>> {
    const TEAM: usize = 0;
    const TAKEDAMAGE: usize = 1;
    const DEADFLAG: usize = 2;
    const BUTTONCHAT: usize = 3;
    const FLAGS: usize = 4;
    const G_SELF: usize = 0;
    const G_TEAM_TEAMS: usize = 1;
    const G_IGNORE_BOTS: usize = 2;
    const F_CLIENTTYPE: usize = 0;
    const F_PLAYER_ALPHA: usize = 1;
    /// `VM_CLIENTTYPE_BOT`.
    const CLIENTTYPE_BOT: f32 = 2.0;
    /// `FLAG_NOTARGET`.
    const NOTARGET: i32 = 128;
    let e = a[0][0];
    let no = Ok(float(0.0));
    if env.field_float(e, TEAM)? == env.field_float(env.global(G_SELF), TEAM)? {
        if e == env.global(G_SELF) {
            return no;
        }
        if env.global_true(G_TEAM_TEAMS) && env.field_float(e, TEAM)? != 0.0 {
            return no;
        }
    }
    if env.global_true(G_TEAM_TEAMS) {
        if env.field_float(e, TEAM)? == 0.0 {
            return no;
        }
    } else if env.global_true(G_IGNORE_BOTS) && f32::from_bits(env.call(F_CLIENTTYPE, &[[e, 0, 0]])?[0]) == CLIENTTYPE_BOT {
        return no;
    }
    if !env.field_true(e, TAKEDAMAGE)? || env.field_true(e, DEADFLAG)? || env.field_true(e, BUTTONCHAT)? {
        return no;
    }
    let alpha = f32::from_bits(env.call(F_PLAYER_ALPHA, &[[e, 0, 0], [env.global(G_SELF), 0, 0]])?[0]);
    if alpha < 0.2 || bitand(env.field_float(e, FLAGS)?, NOTARGET) != 0.0 {
        return no;
    }
    Ok(float(1.0))
}

/// `havocbot_aim` (`server/havocbot.qc`): ten times a second, a bot
/// notes where it and its enemy (or its goal) are and how they move, for
/// its aim to read after its reaction time (`bot_aim_lag_additem`, at
/// `time + ping`). The vertical speeds count only in water. Switched by
/// `sv_rust_bot_aim`.
pub(super) const HAVOCBOT_AIM: Rule = Rule {
    function: "havocbot_aim",
    cvar: "sv_rust_bot_aim",
    code: 0x643bef3f247680ac,
    parms: &[],
    returns: 0,
    fields: &["nextaim", "velocity", "waterlevel", "enemy", "ping", "origin", "goalcurrent"],
    globals: &["self", "time"],
    calls: &["bot_aim_lag_additem"],
    strings: &[],
    run: RuleRun::Acts(havocbot_aim),
};

/// `void(void)`.
fn havocbot_aim(env: &mut RuleEnv, _: &[[u32; 3]]) -> anyhow::Result<Option<[u32; 3]>> {
    const NEXTAIM: usize = 0;
    const VELOCITY: usize = 1;
    const WATERLEVEL: usize = 2;
    const ENEMY: usize = 3;
    const PING: usize = 4;
    const ORIGIN: usize = 5;
    const GOALCURRENT: usize = 6;
    const G_SELF: usize = 0;
    const G_TIME: usize = 1;
    const F_LAG_ADDITEM: usize = 0;
    let done = |env: &RuleEnv| Ok(Some([env.vm.globals[0]; 3]));
    let vec = |v: [f32; 3]| v.map(f32::to_bits);
    let fl = |x: f32| [x.to_bits(), 0, 0];
    let me = env.global(G_SELF);
    let now = env.global_float(G_TIME);
    if now < env.field_float(me, NEXTAIM)? {
        return done(env);
    }
    env.set_field_float(me, NEXTAIM, now + 0.1)?;
    let mut selfvel = env.field_vec(me, VELOCITY)?;
    if !env.field_true(me, WATERLEVEL)? {
        selfvel[2] = 0.0;
    }
    let enemy = env.field(me, ENEMY)?;
    let (target, origin, velocity) = if Vm::truth(enemy) {
        let mut enemyvel = env.field_vec(enemy, VELOCITY)?;
        if !env.field_true(enemy, WATERLEVEL)? {
            enemyvel[2] = 0.0;
        }
        (enemy, env.field_vec(enemy, ORIGIN)?, enemyvel)
    } else {
        let goal = env.field(me, GOALCURRENT)?;
        (0, env.field_vec(goal, ORIGIN)?, [0.0; 3])
    };
    let when = now + env.field_float(me, PING)?;
    let args = [fl(when), fl(0.0), fl(0.0), [target, 0, 0], vec(env.field_vec(me, ORIGIN)?), vec(selfvel), vec(origin), vec(velocity)];
    env.call(F_LAG_ADDITEM, &args)?;
    done(env)
}

/// `havocbot_chooseenemy` (`server/havocbot.qc`): a bot keeps its enemy
/// while it may attack it and, once it chose it, while it sees it, it is
/// within 1000 units and its own health is over 30; otherwise, every
/// `bot_ai_enemydetectioninterval`, it takes the nearest it may attack
/// and sees (by the middle of its box), within
/// `bot_ai_enemydetectionradius`, of those marked `bot_attack`. Without
/// a weapon and nobody in sight, it looks once more through what is
/// transparent. None for `bot_nofire` or an independent player.
/// Switched by `sv_rust_bot_aim`.
pub(super) const HAVOCBOT_CHOOSEENEMY: Rule = Rule {
    function: "havocbot_chooseenemy",
    cvar: "sv_rust_bot_aim",
    code: 0x8d79bc24eae2dac7,
    parms: &[],
    returns: 0,
    fields: &[
        "clipgroup",
        "enemy",
        "havocbot_chooseenemy_finished",
        "havocbot_stickenemy",
        "origin",
        "view_ofs",
        "health",
        "bot_attack",
        "absmin",
        "absmax",
        "chain",
        "weapons",
        "dphitcontentsmask",
    ],
    globals: &["self", "time", "bot_nofire", "bot_ai_enemydetectioninterval", "bot_ai_enemydetectionradius", "trace_ent", "trace_fraction"],
    calls: &["bot_aim_shouldattack", "vm_traceline", "findchainfloat"],
    strings: &[],
    run: RuleRun::Acts(havocbot_chooseenemy),
};

/// `void(void)`.
fn havocbot_chooseenemy(env: &mut RuleEnv, _: &[[u32; 3]]) -> anyhow::Result<Option<[u32; 3]>> {
    const CLIPGROUP: usize = 0;
    const ENEMY: usize = 1;
    const FINISHED: usize = 2;
    const STICKENEMY: usize = 3;
    const ORIGIN: usize = 4;
    const VIEW_OFS: usize = 5;
    const HEALTH: usize = 6;
    const BOT_ATTACK: usize = 7;
    const ABSMIN: usize = 8;
    const ABSMAX: usize = 9;
    const CHAIN: usize = 10;
    const WEAPONS: usize = 11;
    const HITCONTENTSMASK: usize = 12;
    const G_SELF: usize = 0;
    const G_TIME: usize = 1;
    const G_NOFIRE: usize = 2;
    const G_INTERVAL: usize = 3;
    const G_RADIUS: usize = 4;
    const G_TRACE_ENT: usize = 5;
    const G_TRACE_FRACTION: usize = 6;
    const F_SHOULDATTACK: usize = 0;
    const F_TRACELINE: usize = 1;
    const F_FINDCHAINFLOAT: usize = 2;
    /// `PLAYER_INDPENDENT_CLIPGROUP`.
    const INDEPENDENT: f32 = 1337.0;
    /// `VM_DPCONTENTS_OPAQUE`.
    const OPAQUE: f32 = 4096.0;
    let done = |env: &RuleEnv| Ok(Some([env.vm.globals[0]; 3]));
    let vec = |v: [f32; 3]| v.map(f32::to_bits);
    let fl = |x: f32| [x.to_bits(), 0, 0];
    let me = env.global(G_SELF);
    if env.global_true(G_NOFIRE) || env.field_float(me, CLIPGROUP)? == INDEPENDENT {
        env.set_field(me, ENEMY, 0)?;
        return done(env);
    }
    let enemy = env.field(me, ENEMY)?;
    if Vm::truth(enemy) {
        if !Vm::truth(env.call(F_SHOULDATTACK, &[[enemy, 0, 0]])?[0]) {
            // Dead or the like: another, now.
            let me = env.global(G_SELF);
            env.set_field(me, ENEMY, 0)?;
            let now = env.global_float(G_TIME);
            env.set_field_float(me, FINISHED, now)?;
        } else if env.field_true(me, STICKENEMY)? {
            // Kept while seen, near, and healthy enough.
            let eye = add(env.field_vec(me, ORIGIN)?, env.field_vec(me, VIEW_OFS)?);
            let enemy = env.field(me, ENEMY)?;
            let at = add(env.field_vec(enemy, ORIGIN)?, scale(env.field_vec(enemy, VIEW_OFS)?, 0.5));
            env.call(F_TRACELINE, &[vec(eye), vec(at), fl(0.0), [0, 0, 0]])?;
            let me = env.global(G_SELF);
            let seen = env.global(G_TRACE_ENT) == env.field(me, ENEMY)? || env.global_float(G_TRACE_FRACTION) == 1.0;
            if seen {
                let enemy = env.field(me, ENEMY)?;
                if vlen(sub(env.field_vec(enemy, ORIGIN)?, env.field_vec(me, ORIGIN)?)) < 1000.0 && env.field_float(me, HEALTH)? > 30.0 {
                    let until = env.global_float(G_TIME) + env.global_float(G_INTERVAL);
                    env.set_field_float(me, FINISHED, until)?;
                    return done(env);
                }
            }
            env.set_field_float(me, STICKENEMY, 0.0)?;
        }
    }
    let me = env.global(G_SELF);
    if env.global_float(G_TIME) < env.field_float(me, FINISHED)? {
        return done(env);
    }
    let until = env.global_float(G_TIME) + env.global_float(G_INTERVAL);
    env.set_field_float(me, FINISHED, until)?;
    let eye = add(env.field_vec(me, ORIGIN)?, env.field_vec(me, VIEW_OFS)?);
    let (mut best, mut best_rating) = (0u32, 100000000.0f32);
    let bot_attack = env.field_ofs(BOT_ATTACK);
    let first = env.call(F_FINDCHAINFLOAT, &[[bot_attack, 0, 0], fl(1.0)])?[0];
    let mut saved_mask = 0.0;
    let mut pass = 0.0f32;
    loop {
        let mut head = first;
        while Vm::truth(head) {
            let v = scale(add(env.field_vec(head, ABSMIN)?, env.field_vec(head, ABSMAX)?), 0.5);
            let rating = vlen(sub(v, eye));
            if rating < env.global_float(G_RADIUS) && best_rating > rating && Vm::truth(env.call(F_SHOULDATTACK, &[[head, 0, 0]])?[0]) {
                env.call(F_TRACELINE, &[vec(eye), vec(v), fl(1.0), [env.global(G_SELF), 0, 0]])?;
                if env.global(G_TRACE_ENT) == head || env.global_float(G_TRACE_FRACTION) >= 1.0 {
                    (best, best_rating) = (head, rating);
                }
            }
            head = env.field(head, CHAIN)?;
        }
        // Once more through what is transparent, for a bot without
        // weapons that saw no one.
        let me = env.global(G_SELF);
        if Vm::truth(best) || env.field_true(me, WEAPONS)? || Vm::truth(pass.to_bits()) {
            break;
        }
        saved_mask = env.field_float(me, HITCONTENTSMASK)?;
        env.set_field_float(me, HITCONTENTSMASK, OPAQUE)?;
        pass += 1.0;
    }
    let me = env.global(G_SELF);
    if Vm::truth(pass.to_bits()) {
        env.set_field_float(me, HITCONTENTSMASK, saved_mask)?;
    }
    env.set_field(me, ENEMY, best)?;
    env.set_field_float(me, STICKENEMY, 1.0)?;
    done(env)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn angles_wrap_as_the_quakec_writes_them() {
        assert_eq!([wrap(-90.0), wrap(360.0), wrap(725.0)], [270.0, 0.0, 5.0]);
        assert_eq!([turn(190.0), turn(-10.0), turn(180.0)], [-170.0, -10.0, -180.0]);
        assert_eq!([div(1.0, 0.0), div(1.0, 4.0)], [0.0, 0.25]);
    }
}
