//! The rest of the markers (`server/marker.qc`): the players' marker
//! impulses, what a marker sends to clients, whom it is shown to, and
//! its text colours. Switched by `sv_rust_marker`, as the other marker
//! rules ([`super::marker`]).
//!
//! Compatibility kept from the QuakeC as compiled:
//! - the radar icons `RADARICON_WAYPOINT`, `RADARICON_HELPME`,
//!   `RADARICON_HERE` and `RADARICON_DANGER` are all 1 in these progs;
//! - `dt / 256` is compiled as `dt * 0.00390625` (exact);
//! - a vector `!=` compares each float (a NaN differs from itself);
//! - a null `waypointsprite_visible_for_player` stops the QuakeC with its
//!   error: that case stays with it.

use super::{arg, ent, qdiv, vec3};
use crate::vm::{Rule, RuleEnv, RuleRun, Vm};
use rexuiz_game::quakec::{bitand, bitor};

/// A void function's result: the return slot left as it is.
fn void(env: &RuleEnv) -> anyhow::Result<Option<[u32; 3]>> {
    Ok(Some([env.vm.globals[0]; 3]))
}

/// A float result of a call.
fn f(v: [u32; 3]) -> f32 {
    f32::from_bits(v[0])
}

/// QuakeC's vector `!=`: any component differs (as floats).
fn differ(a: [f32; 3], b: [f32; 3]) -> bool {
    a[0] != b[0] || a[1] != b[1] || a[2] != b[2]
}

/// `NET_CSQC_WAYPOINT`: a marker's entity type on the wire.
const NET_CSQC_WAYPOINT: f32 = 9.0;

/// The radar icon every marker impulse gives (see the module's notes).
const RADARICON: f32 = 1.0;

/// `float(void) marker_Customize`: whether the marker is shown to
/// `other`, or to whom a spectator watches (its `clientcamera`), by the
/// marker's `waypointsprite_visible_for_player`.
pub(super) const MARKER_CUSTOMIZE: Rule = Rule {
    function: "marker_Customize",
    cvar: "sv_rust_marker",
    code: 0xe54c0b7b6c1ca882,
    parms: &[],
    returns: 1,
    fields: &["clientcamera", "waypointsprite_visible_for_player"],
    globals: &["self", "other"],
    calls: &[],
    strings: &[],
    run: RuleRun::Acts(|env, _| {
        let mut e = env.global(1);
        let camera = env.field(e, 0)?;
        if camera != e {
            e = camera;
        }
        let visible = env.field(env.global(0), 1)?;
        if visible == 0 {
            return Ok(None);
        }
        let r = env.call_function(visible as usize, &[ent(e)])?;
        Ok(Some(r))
    }),
};

/// `float(entity to, float sendflags) marker_SendEntity`: a marker to a
/// client (`NET_CSQC_WAYPOINT`): its flags (low 7 bits, plus 0x80 with a
/// health bar or within 0.25 s of its `pain_finished`); with 0x80 its
/// health (in 191ths) or the build time left (in 32ths of a second, two
/// bytes from 192); with 64 its origin; with 1 its team; with 2, 4, 8
/// its texts; with 16 its fade times, maximum distance and flags
/// (hideable, the client's own); with 32 its radar icon and colours.
/// Returns 1.
pub(super) const MARKER_SENDENTITY: Rule = Rule {
    function: "marker_SendEntity",
    cvar: "sv_rust_marker",
    code: 0xeba2dbe3ed6971ac,
    parms: &[1, 1],
    returns: 1,
    fields: &["max_health", "pain_finished", "health", "origin", "team", "target", "target2", "target3", "fade_time", "teleport_time", "fade_rate", "currentammo", "exteriormodeltoclient", "cnt", "colormod", "color", "pos1", "pos2"],
    globals: &["self", "MSG_ENTITY", "time"],
    calls: &["vm_WriteByte", "vm_WriteCoord", "vm_WriteString", "vm_WriteShort", "bound", "net_write_color"],
    strings: &[],
    run: RuleRun::Acts(|env, a| {
        const MAX_HEALTH: usize = 0;
        const PAIN_FINISHED: usize = 1;
        let to = a[0][0];
        let msg = [env.global(1), 0, 0];
        env.call(0, &[msg, arg(NET_CSQC_WAYPOINT)])?;
        let mut sf = bitand(f32::from_bits(a[1][0]), 0x7f);
        let me = env.global(0);
        let bar = Vm::truth(env.field(me, MAX_HEALTH)?) || (Vm::truth(env.field(me, PAIN_FINISHED)?) && env.global_float(2) < env.field_float(me, PAIN_FINISHED)? + 0.25);
        if bar {
            sf = bitor(sf, 0x80);
        }
        env.call(0, &[msg, arg(sf)])?;
        if bitand(sf, 0x80) != 0.0 {
            let me = env.global(0);
            if Vm::truth(env.field(me, MAX_HEALTH)?) {
                let h = qdiv(env.field_float(me, 2)?, env.field_float(me, MAX_HEALTH)?) * 191.0;
                env.call(0, &[msg, arg(h)])?;
            } else {
                let dt = env.field_float(me, PAIN_FINISHED)? - env.global_float(2);
                let dt = f(env.call(4, &[arg(0.0), arg(dt * 32.0), arg(16383.0)])?);
                env.call(0, &[msg, arg(bitand(dt, 0xff00) * 0.00390625 + 192.0)])?;
                env.call(0, &[msg, arg(bitand(dt, 0xff))])?;
            }
        }
        if bitand(sf, 64) != 0.0 {
            for k in 0..3 {
                let x = env.field_vec(env.global(0), 3)?[k];
                env.call(1, &[msg, arg(x)])?;
            }
        }
        if bitand(sf, 1) != 0.0 {
            let team = env.field(env.global(0), 4)?;
            env.call(0, &[msg, [team, 0, 0]])?;
        }
        for (bit, field) in [(2, 5), (4, 6), (8, 7)] {
            if bitand(sf, bit) != 0.0 {
                let s = env.field(env.global(0), field)?;
                env.call(2, &[msg, [s, 0, 0]])?;
            }
        }
        if bitand(sf, 16) != 0.0 {
            for field in [8, 9] {
                let x = env.field(env.global(0), field)?;
                env.call(1, &[msg, [x, 0, 0]])?;
            }
            let rate = env.field(env.global(0), 10)?;
            env.call(3, &[msg, [rate, 0, 0]])?;
            let mut fl = 0.0;
            let me = env.global(0);
            if Vm::truth(env.field(me, 11)?) {
                fl = bitor(fl, 1);
            }
            if env.field(me, 12)? == to {
                fl = bitor(fl, 2);
            }
            env.call(0, &[msg, arg(fl)])?;
        }
        if bitand(sf, 32) != 0.0 {
            let cnt = env.field(env.global(0), 13)?;
            env.call(0, &[msg, [cnt, 0, 0]])?;
            for field in [14, 15, 16, 17] {
                let c = env.field_vector(env.global(0), field)?;
                env.call(5, &[msg, c])?;
            }
        }
        Ok(Some(arg(1.0)))
    }),
};

/// `void(entity m, vector clr1, vector clr2, vector clr3)
/// marker_text_update`: the marker's three text colours (`color`,
/// `pos1`, `pos2`) set and sent (flag 32) when any differs.
pub(super) const MARKER_TEXT_UPDATE: Rule = Rule {
    function: "marker_text_update",
    cvar: "sv_rust_marker",
    code: 0x8b8d47a9778a251d,
    parms: &[1, 3, 3, 3],
    returns: 0,
    fields: &["color", "pos1", "pos2", "SendFlags"],
    globals: &[],
    calls: &[],
    strings: &[],
    run: RuleRun::Acts(|env, a| {
        let m = a[0][0];
        let clr = [1, 2, 3].map(|k| a[k].map(f32::from_bits));
        if differ(env.field_vec(m, 0)?, clr[0]) || differ(env.field_vec(m, 1)?, clr[1]) || differ(env.field_vec(m, 2)?, clr[2]) {
            if m == 0 {
                // A write to the world: the QuakeC stops with its error.
                return Ok(None);
            }
            for k in 0..3 {
                env.set_field_vec(m, k, clr[k])?;
            }
            let flags = bitor(env.field_float(m, 3)?, 32);
            env.set_field_float(m, 3, flags)?;
        }
        void(env)
    }),
};

/// Where a marker impulse puts its marker.
#[derive(Clone, Copy)]
enum At {
    Origin,
    Cursor,
    Death,
}

/// `void(float imp) marker_impulse`: a player's marker impulse:
/// - 30 to 32: a personal waypoint at its origin, where it aims, or
///   where it died (when it has died somewhere);
/// - 33: "help me" attached to it, alive in a team game (else its
///   carrier's marker pinged);
/// - 34 to 36: "here", 37 to 39: "danger", at the same three places;
/// - 47: its personal waypoint cleared, 48: all its markers cleared.
///
/// Each marker made gets its radar icon and colour and is pinged; the
/// player is told, except for the places it aims at.
pub(super) const MARKER_IMPULSE: Rule = Rule {
    function: "marker_impulse",
    cvar: "sv_rust_marker",
    code: 0x427e2a140d9ab943,
    parms: &[1],
    returns: 0,
    fields: &["origin", "cursor_trace_endpos", "death_origin", "deadflag", "waypointsprite_attachedforcarrier"],
    globals: &["self", "DEAD_NO", "team_teams"],
    calls: &["marker_DeployPersonal", "marker_UpdateTeamRadar", "marker_Ping", "vm_sprint", "vlen", "marker_Attach", "marker_DeployFixed", "marker_ClearPersonal", "marker_ClearOwned"],
    strings: &[
        "waypoint",
        "personal waypoint spawned at location\n",
        "personal waypoint spawned at death location\n",
        "helpme",
        "HELP ME attached\n",
        "here",
        "HERE spawned at location\n",
        "HERE spawned at death location\n",
        "danger",
        "DANGER spawned at location\n",
        "DANGER spawned at death location\n",
        "personal waypoint cleared\n",
        "all waypoints cleared\n",
    ],
    run: RuleRun::Acts(|env, a| {
        const DEPLOY_PERSONAL: usize = 0;
        const RADAR: usize = 1;
        const PING: usize = 2;
        const SPRINT: usize = 3;
        const VLEN: usize = 4;
        const DEPLOY_FIXED: usize = 6;
        let imp = f32::from_bits(a[0][0]);
        let tell = |env: &mut RuleEnv, k: usize| -> anyhow::Result<()> {
            env.call(SPRINT, &[ent(env.global(0)), env.string(k)])?;
            Ok(())
        };
        // Radar, then ping, for a marker made.
        let show = |env: &mut RuleEnv, wp: u32, colour: [f32; 3]| -> anyhow::Result<()> {
            if Vm::truth(wp) {
                env.call(RADAR, &[ent(wp), arg(RADARICON), vec3(colour)])?;
                env.call(PING, &[ent(wp)])?;
            }
            Ok(())
        };
        let place = |env: &mut RuleEnv, at: At| -> anyhow::Result<Option<[u32; 3]>> {
            let me = env.global(0);
            Ok(match at {
                At::Origin => Some(env.field_vector(me, 0)?),
                At::Cursor => Some(env.field_vector(me, 1)?),
                At::Death => {
                    let death = env.field_vector(me, 2)?;
                    if Vm::truth(env.call(VLEN, &[death])?[0]) {
                        let me = env.global(0);
                        Some(env.field_vector(me, 2)?)
                    } else {
                        None
                    }
                }
            })
        };
        // (impulse, fixed marker name or personal, place, message)
        let table: [(f32, Option<usize>, At, Option<usize>, [f32; 3]); 9] = [
            (30.0, None, At::Origin, Some(1), [0.0, 1.0, 1.0]),
            (31.0, None, At::Cursor, None, [0.0, 1.0, 1.0]),
            (32.0, None, At::Death, Some(2), [0.0, 1.0, 1.0]),
            (34.0, Some(5), At::Origin, Some(6), [0.0, 1.0, 0.0]),
            (35.0, Some(5), At::Cursor, None, [0.0, 1.0, 0.0]),
            (36.0, Some(5), At::Death, Some(7), [0.0, 1.0, 0.0]),
            (37.0, Some(8), At::Origin, Some(9), [1.0, 0.5, 0.0]),
            (38.0, Some(8), At::Cursor, None, [1.0, 0.5, 0.0]),
            (39.0, Some(8), At::Death, Some(10), [1.0, 0.5, 0.0]),
        ];
        if imp == 33.0 {
            let me = env.global(0);
            if env.field_float(me, 3)? == env.global_float(1) && Vm::truth(env.global(2)) {
                let mut wp = env.call(5, &[env.string(3), arg(1.0)])?[0];
                if Vm::truth(wp) {
                    env.call(RADAR, &[ent(wp), arg(RADARICON), vec3([1.0, 0.5, 0.0])])?;
                }
                if !Vm::truth(wp) {
                    wp = env.field(env.global(0), 4)?;
                }
                if Vm::truth(wp) {
                    env.call(PING, &[ent(wp)])?;
                }
                tell(env, 4)?;
            }
            return void(env);
        }
        if imp == 47.0 || imp == 48.0 {
            let (call, message) = if imp == 47.0 { (7, 11) } else { (8, 12) };
            env.call(call, &[])?;
            tell(env, message)?;
            return void(env);
        }
        // The compiled switch tests 30 to 39 before 47 and 48: the same
        // single match.
        for (n, fixed, at, message, colour) in table {
            if imp != n {
                continue;
            }
            let Some(o) = place(env, at)? else { return void(env) };
            let wp = match fixed {
                None => env.call(DEPLOY_PERSONAL, &[env.string(0), o])?[0],
                Some(name) => env.call(DEPLOY_FIXED, &[env.string(name), arg(0.0), o])?[0],
            };
            show(env, wp, colour)?;
            if let Some(k) = message {
                tell(env, k)?;
            }
            return void(env);
        }
        void(env)
    }),
};
