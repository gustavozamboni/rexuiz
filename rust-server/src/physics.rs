//! A server frame and the entities' movement (`SV_Physics` and what it
//! calls in `sv_phys.c`): the program's `StartFrame`, each entity's think
//! and its movement by `movetype`, the touches, then `EndFrame`.
//!
//! Compatibility rules kept from DarkPlacesRM, with its default
//! `sv_gameplayfix_*` values (read from the cvars each frame):
//!
//! - An entity made during a frame neither thinks nor moves until the
//!   next one (`sv_gameplayfix_delayprojectiles` 1).
//! - A think may run several times in a frame when it asks for a time
//!   still inside it (`sv_gameplayfix_multiplethinksperframe` 1), at
//!   most 128 times.
//! - Projectiles slide along what they hit for the rest of the frame
//!   (`sv_gameplayfix_slidemoveprojectiles` 1); a bouncing grenade comes
//!   to rest from the speed into the floor, not the vertical speed
//!   (`sv_gameplayfix_grenadebouncedownslopes` 1).
//! - Touches nest at most 8 deep ("Too much recursive touches!").
//!
//! Not yet: the network players' input (`SV_ApplyClientMove`), sounds
//! sent to clients (`sv_sound_land`, `sv_sound_watersplash`), ODE
//! physics (`MOVETYPE_PHYSICS` only thinks) and
//! `sv_gameplayfix_nudgeoutofsolid` (0 by default).

use anyhow::{Context, Result, bail};
use rexuiz_assets::collision::{supercontents, trace_box};
use rexuiz_assets::math::{self, Vec3};

use crate::server::{Engine, MARK_SETORIGIN_CAUGHT, MARK_WAIT_FOR_SETORIGIN, Server, movetype, solid};
use crate::vm::Vm;
use crate::world::{TraceResult, kind};

/// `FL_FLY`, `FL_SWIM`, `FL_ONGROUND`, `FL_WATERJUMP`.
const FL_FLY: i32 = 1;
const FL_SWIM: i32 = 2;
const FL_ONGROUND: i32 = 512;
const FL_WATERJUMP: i32 = 2048;

/// `MAX_CLIP_PLANES`: bumps of one move.
const MAX_CLIP_PLANES: usize = 5;
/// `STOP_EPSILON`: velocity parts this small become 0 after a clip.
const STOP_EPSILON: f32 = 0.1;
/// `CONTENTS_EMPTY` and `CONTENTS_WATER`, Quake's contents.
const CONTENTS_EMPTY: f32 = -1.0;
const CONTENTS_WATER: i32 = -3;
/// Touches calling touches, at most (`SV_LinkEdict_TouchAreaGrid_Call`).
const MAX_TOUCH_DEPTH: u32 = 8;

/// `Mod_Q1BSP_NativeContentsFromSuperContents`: Quake's `CONTENTS_*`
/// (-1 empty to -6 sky) for supercontents.
pub fn native_contents(c: i32) -> i32 {
    use supercontents as sc;
    if c & (sc::SOLID | sc::BODY) != 0 {
        -2
    } else if c & sc::SKY != 0 {
        -6
    } else if c & sc::LAVA != 0 {
        -5
    } else if c & sc::SLIME != 0 {
        -4
    } else if c & sc::WATER != 0 {
        -3
    } else {
        -1
    }
}

/// `ClipVelocity`: `v` slid along the plane of `normal`, bounced by
/// `overbounce` (1: none); parts within [`STOP_EPSILON`] of 0 become 0.
pub fn clip_velocity(v: Vec3, normal: Vec3, overbounce: f32) -> Vec3 {
    let backoff = -math::dot(v, normal) * overbounce;
    std::array::from_fn(|i| {
        let x = v[i] + backoff * normal[i];
        if x > -STOP_EPSILON && x < STOP_EPSILON { 0.0 } else { x }
    })
}

fn cross(a: Vec3, b: Vec3) -> Vec3 {
    [a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0]]
}

/// Angles kept within 0 to 360 (`SV_PushMove`'s end).
fn wrap_angles(a: Vec3) -> Vec3 {
    a.map(|x| x - 360.0 * (x * (1.0 / 360.0)).floor())
}

impl Engine {
    fn flag(&self, name: &str) -> bool {
        self.console.cvars.number(name) != 0.0
    }

    fn flags(&self, vm: &Vm, n: u32) -> i32 {
        vm.field_float(n, self.fields.flags) as i32
    }

    fn set_flags(&self, vm: &mut Vm, n: u32, flags: i32) {
        vm.set_field_float(n, self.fields.flags, flags as f32);
    }

    /// Run QuakeC function `function` with `self` and `other` set and
    /// `time` at `time` (`ExecuteProgram`); the null function is an error,
    /// as in DarkPlacesRM (`what` names it).
    fn run_function(&mut self, vm: &mut Vm, function: i32, self_: u32, other: u32, time: f64, what: &str) -> Result<()> {
        if function <= 0 || function as usize >= vm.progs.functions.len() {
            // Name the entity too: its number and classname.
            let classname = String::from_utf8_lossy(vm.string(vm.field_int(self_, self.fields.classname))).into_owned();
            bail!("QC function {what} is missing (entity {self_}, {classname:?})");
        }
        let g = self.globals;
        vm.set_float(g.time as usize, time as f32);
        vm.set_int(g.self_ as usize, self_ as i32);
        vm.set_int(g.other as usize, other as i32);
        vm.execute(function as usize, self)
    }

    /// `SV_CheckVelocity`: NaNs become 0, a tiny velocity 0, and the
    /// speed at most `sv_maxvelocity`.
    pub fn check_velocity(&mut self, vm: &mut Vm, n: u32) {
        let f = self.fields;
        let (mut v, mut o) = (vm.field_vector(n, f.velocity), vm.field_vector(n, f.origin));
        for i in 0..3 {
            if v[i].is_nan() {
                self.print(format!("Got a NaN velocity on entity #{n}"));
                v[i] = 0.0;
            }
            if o[i].is_nan() {
                self.print(format!("Got a NaN origin on entity #{n}"));
                o[i] = 0.0;
            }
        }
        vm.set_field_vector(n, f.origin, o);
        let length2 = math::dot(v, v);
        if length2 < 0.0001 {
            v = [0.0; 3];
        }
        let max = self.console.cvars.number("sv_maxvelocity");
        if length2 > max * max {
            v = math::scale(v, max / length2.sqrt());
        }
        vm.set_field_vector(n, f.velocity, v);
    }

    /// `SV_RunThink`: run `think` while `nextthink` falls in this frame;
    /// false when the entity removed itself.
    pub fn run_think(&mut self, vm: &mut Vm, n: u32) -> Result<bool> {
        let f = self.fields;
        let end = self.time + self.frame_time;
        let next = f64::from(vm.field_float(n, f.nextthink));
        if next <= 0.0 || next > end {
            return Ok(true);
        }
        let several = self.flag("sv_gameplayfix_multiplethinksperframe");
        for _ in 0..128 {
            if self.is_free(n) {
                break;
            }
            let time = self.time.max(f64::from(vm.field_float(n, f.nextthink)));
            vm.set_field_float(n, f.nextthink, 0.0);
            let think = vm.field_int(n, f.think);
            self.run_function(vm, think, n, 0, time, "self.think")?;
            // A think asking for the time it was told, or a later frame,
            // waits for the next frame.
            let next = f64::from(vm.field_float(n, f.nextthink));
            if next <= f64::from(time as f32) || next > end || !several {
                break;
            }
        }
        Ok(!self.is_free(n))
    }

    /// `VM_SetTraceGlobals` for a touch from a move.
    fn trace_globals(&self, vm: &mut Vm, t: &TraceResult) {
        let g = self.globals;
        let tr = &t.trace;
        let flag = |b: bool| if b { 1.0 } else { 0.0 };
        vm.set_float(g.trace_allsolid as usize, flag(tr.all_solid));
        vm.set_float(g.trace_startsolid as usize, flag(tr.start_solid));
        vm.set_float(g.trace_fraction as usize, tr.fraction);
        vm.set_float(g.trace_inwater as usize, 0.0);
        vm.set_float(g.trace_inopen as usize, 0.0);
        vm.set_vector(g.trace_endpos as usize, tr.end);
        vm.set_vector(g.trace_plane_normal as usize, tr.normal);
        vm.set_float(g.trace_plane_dist as usize, math::dot(tr.normal, tr.end));
        vm.set_int(g.trace_ent as usize, t.ent.unwrap_or(0) as i32);
        vm.set_float(g.trace_dpstartcontents as usize, t.start_contents as f32);
        vm.set_float(g.trace_dphitcontents as usize, tr.contents as f32);
        vm.set_float(g.trace_dphitq3surfaceflags as usize, tr.surface_flags as f32);
        vm.set_int(g.trace_dphittexturename as usize, 0);
    }

    /// `SV_Impact`: `e1` ran into `trace.ent`; each one's `touch` runs
    /// with the other as `other`. `self` and `other` are restored after.
    fn impact(&mut self, vm: &mut Vm, e1: u32, t: &TraceResult) -> Result<()> {
        let Some(e2) = t.ent else { return Ok(()) };
        let f = self.fields;
        let g = self.globals;
        let (old_self, old_other) = (vm.int(g.self_ as usize), vm.int(g.other as usize));
        self.trace_globals(vm, t);
        let touches = |e: &Engine, vm: &Vm, n: u32| vm.field_int(n, f.touch) != 0 && vm.field_float(n, f.solid) != solid::NOT && !e.is_free(n);
        if !self.is_free(e2) && touches(self, vm, e1) {
            let touch = vm.field_int(e1, f.touch);
            self.run_function(vm, touch, e1, e2, self.time, "self.touch")?;
        }
        if !self.is_free(e1) && touches(self, vm, e2) {
            vm.set_vector(g.trace_endpos as usize, vm.field_vector(e2, f.origin));
            vm.set_vector(g.trace_plane_normal as usize, t.trace.normal.map(|x| -x));
            vm.set_float(g.trace_plane_dist as usize, -math::dot(t.trace.normal, t.trace.end));
            vm.set_int(g.trace_ent as usize, e1 as i32);
            for slot in [g.trace_dpstartcontents, g.trace_dphitcontents, g.trace_dphitq3surfaceflags, g.trace_dphittexturename] {
                vm.set_int(slot as usize, 0);
            }
            let touch = vm.field_int(e2, f.touch);
            self.run_function(vm, touch, e2, e1, self.time, "self.touch")?;
        }
        vm.set_int(g.self_ as usize, old_self);
        vm.set_int(g.other as usize, old_other);
        Ok(())
    }

    /// `SV_EntitiesInBox`: the linked entities whose box meets
    /// `mins..maxs`, by number.
    pub fn entities_in_box(&self, mins: Vec3, maxs: Vec3) -> Vec<u32> {
        self.linked_in(mins, maxs).collect()
    }

    /// `existsonlyfor`: whether `a` and `b` may meet. An entity that
    /// exists only for one player meets that player, its owner's and its
    /// own group.
    fn meet(&self, vm: &Vm, a: u32, b: u32) -> bool {
        let f = self.fields;
        let only = |x: u32, y: u32| {
            let o = vm.field_int(x, f.existsonlyfor);
            o == 0 || o == y as i32 || o == vm.field_int(y, f.existsonlyfor) || o == vm.field_int(y, f.owner)
        };
        only(a, b) && only(b, a)
    }

    /// `SV_LinkEdict_TouchAreaGrid`: run the `touch` of each trigger
    /// (`SOLID_TRIGGER`) whose box meets entity `n`'s, with `n` as
    /// `other`.
    pub fn touch_triggers(&mut self, vm: &mut Vm, n: u32) -> Result<()> {
        let f = self.fields;
        if n == 0 || self.is_free(n) || vm.field_float(n, f.solid) == solid::NOT {
            return Ok(());
        }
        let e = &self.edicts[n as usize];
        let list = self.entities_in_box(e.absmin, e.absmax);
        let g = self.globals;
        let (old_self, old_other) = (vm.int(g.self_ as usize), vm.int(g.other as usize));
        // `sv_debug_triggers 1`: each trigger a player is in, logged with
        // its velocity before and after the trigger's `touch`.
        let debug = n <= self.max_clients && self.flag("sv_debug_triggers");
        for touch in list {
            if touch != n && !self.is_free(touch) && vm.field_float(touch, f.solid) == solid::TRIGGER && vm.field_int(touch, f.touch) != 0 {
                // DarkPlacesRM stops at the first trigger that is not
                // for this entity.
                if !self.meet(vm, touch, n) {
                    if debug {
                        self.print(format!("triggers: player {n} stopped at {touch}, which is for another\n"));
                    }
                    return Ok(());
                }
                let before = vm.field_vector(n, f.velocity);
                self.touch_trigger(vm, touch, n)?;
                if debug {
                    let class = String::from_utf8_lossy(vm.string(vm.field_int(touch, f.classname))).into_owned();
                    self.print(format!(
                        "triggers: player {n} at {:?} in {touch} {class} (modelindex {}): velocity {before:?} then {:?}\n",
                        vm.field_vector(n, f.origin),
                        vm.field_float(touch, f.modelindex),
                        vm.field_vector(n, f.velocity)
                    ));
                }
            }
            if self.is_free(n) {
                break;
            }
        }
        vm.set_int(g.self_ as usize, old_self);
        vm.set_int(g.other as usize, old_other);
        Ok(())
    }

    /// `SV_LinkEdict_TouchAreaGrid_Call`: trigger `touch` touched by
    /// `ent`, with the trace globals of a hit at the trigger's origin.
    fn touch_trigger(&mut self, vm: &mut Vm, touch: u32, ent: u32) -> Result<()> {
        if self.touch_depth >= MAX_TOUCH_DEPTH {
            self.print("SV_LinkEdict_TouchAreaGrid: Too much recursive touches!");
            return Ok(());
        }
        let f = self.fields;
        let g = self.globals;
        for (slot, v) in [(g.trace_allsolid, 0.0), (g.trace_startsolid, 0.0), (g.trace_fraction, 1.0), (g.trace_inwater, 0.0), (g.trace_inopen, 1.0), (g.trace_plane_dist, 0.0)] {
            vm.set_float(slot as usize, v);
        }
        vm.set_vector(g.trace_endpos as usize, vm.field_vector(touch, f.origin));
        vm.set_vector(g.trace_plane_normal as usize, [0.0, 0.0, 1.0]);
        vm.set_int(g.trace_ent as usize, ent as i32);
        for slot in [g.trace_dpstartcontents, g.trace_dphitcontents, g.trace_dphitq3surfaceflags, g.trace_dphittexturename] {
            vm.set_int(slot as usize, 0);
        }
        self.touch_depth += 1;
        let function = vm.field_int(touch, f.touch);
        let result = self.run_function(vm, function, touch, ent, self.time, "self.touch");
        self.touch_depth -= 1;
        result
    }

    /// The trace kind of entity `n`'s own moves (`SV_PushEntity`).
    fn move_kind(&self, vm: &Vm, n: u32) -> i32 {
        let f = self.fields;
        let (mt, s) = (vm.field_float(n, f.movetype), vm.field_float(n, f.solid));
        if mt == movetype::FLYMISSILE {
            kind::MISSILE
        } else if mt == movetype::FLY_WORLDONLY {
            kind::WORLDONLY
        } else if s == solid::TRIGGER || s == solid::NOT {
            kind::NOMONSTERS
        } else {
            kind::NORMAL
        }
    }

    /// `SV_PushEntity`: move entity `n` by `push` as far as it goes,
    /// link it (and touch triggers when `link`), then run the touches
    /// of what it hit. The flag is false when a touch moved it
    /// (`setorigin`): the move is over.
    fn push_entity(&mut self, vm: &mut Vm, n: u32, push: Vec3, link: bool) -> Result<(TraceResult, bool)> {
        let f = self.fields;
        let start = vm.field_vector(n, f.origin);
        let end = math::add(start, push);
        let mask = self.hit_mask(vm, n);
        let t = self.trace(vm, start, vm.field_vector(n, f.mins), vm.field_vector(n, f.maxs), end, self.move_kind(vm, n), n, mask);
        if t.world_start_solid {
            return Ok((t, true));
        }
        vm.set_field_vector(n, f.origin, t.trace.end);
        self.edicts[n as usize].mark = MARK_WAIT_FOR_SETORIGIN;
        self.link(vm, n);
        if link {
            self.touch_triggers(vm, n)?;
        }
        if let Some(hit) = t.ent
            && !self.is_free(n)
            && vm.field_float(n, f.solid) >= solid::TRIGGER
            && (self.flags(vm, n) & FL_ONGROUND == 0 || vm.field_int(n, f.groundentity) != hit as i32)
        {
            self.impact(vm, n, &t)?;
        }
        let e = &mut self.edicts[n as usize];
        let caught = e.mark == MARK_SETORIGIN_CAUGHT;
        e.mark = 0;
        Ok((t, !caught))
    }

    /// `SV_Gravity`: this frame's fall in speed, `gravity` (1 when 0)
    /// times `sv_gravity`.
    fn gravity(&self, vm: &Vm, n: u32) -> f32 {
        let g = match vm.field_float(n, self.fields.gravity) {
            0.0 => 1.0,
            g => g,
        };
        g * self.console.cvars.number("sv_gravity") * self.frame_time as f32
    }

    /// `SV_FlyMove` without its step-up (`stepheight` 0, as
    /// `sv_gameplayfix_stepmultipletimes` 0 asks): move for `time`
    /// seconds, sliding along up to [`MAX_CLIP_PLANES`] planes. Returns
    /// the blocked flags (1 floor, 2 wall, 4 dead stop, 8 moved by a
    /// touch) and the normal of the last wall hit, if any.
    fn fly_move(&mut self, vm: &mut Vm, n: u32, time: f32, apply_gravity: bool) -> Result<(i32, Option<Vec3>)> {
        let f = self.fields;
        if time <= 0.0 {
            return Ok((0, None));
        }
        let mut step_normal = None;
        let restore = vm.field_vector(n, f.velocity);
        let on_ground_rule = |e: &Engine, vm: &Vm| !e.flag("sv_gameplayfix_nogravityonground") || e.flags(vm, n) & FL_ONGROUND == 0;
        let half = self.flag("sv_gameplayfix_gravityunaffectedbyticrate");
        let mut gravity = 0.0;
        if apply_gravity {
            gravity = self.gravity(vm, n);
            if on_ground_rule(self, vm) {
                let mut v = vm.field_vector(n, f.velocity);
                v[2] -= if half { gravity * 0.5 } else { gravity };
                vm.set_field_vector(n, f.velocity, v);
            }
        }
        let mut blocked = 0;
        let primal = vm.field_vector(n, f.velocity);
        let mut original = primal;
        let mut planes: Vec<Vec3> = Vec::new();
        let mut time_left = time;
        for _ in 0..MAX_CLIP_PLANES {
            let v = vm.field_vector(n, f.velocity);
            if v == [0.0; 3] {
                break;
            }
            let (t, stayed) = self.push_entity(vm, n, math::scale(v, time_left), false)?;
            if !stayed {
                blocked |= 8;
                break;
            }
            if t.world_start_solid && t.trace.all_solid {
                vm.set_field_vector(n, f.velocity, restore);
                return Ok((3, step_normal));
            }
            if t.trace.fraction == 1.0 {
                break;
            }
            let normal = t.trace.normal;
            if normal[2] != 0.0 {
                if normal[2] > 0.7 {
                    blocked |= 1;
                    self.set_flags(vm, n, self.flags(vm, n) | FL_ONGROUND);
                    vm.set_field_int(n, f.groundentity, t.ent.unwrap_or(0) as i32);
                }
            } else {
                blocked |= 2;
                step_normal = Some(normal);
            }
            if t.trace.fraction >= 0.001 {
                original = vm.field_vector(n, f.velocity);
                planes.clear();
            }
            time_left *= 1.0 - t.trace.fraction;
            if planes.len() >= MAX_CLIP_PLANES {
                vm.set_field_vector(n, f.velocity, [0.0; 3]);
                blocked = 3;
                break;
            }
            planes.push(normal);
            // A velocity along every plane, else along the crease of two.
            let along = (0..planes.len()).find_map(|i| {
                let nv = clip_velocity(original, planes[i], 1.0);
                (0..planes.len()).all(|j| j == i || math::dot(nv, planes[j]) >= 0.0).then_some(nv)
            });
            match along {
                Some(nv) => vm.set_field_vector(n, f.velocity, nv),
                None if planes.len() == 2 => {
                    let dir = math::normalize(cross(planes[0], planes[1]));
                    let d = math::dot(dir, vm.field_vector(n, f.velocity));
                    vm.set_field_vector(n, f.velocity, math::scale(dir, d));
                }
                None => {
                    vm.set_field_vector(n, f.velocity, [0.0; 3]);
                    blocked = 7;
                    break;
                }
            }
            // Never back the way it came.
            if math::dot(vm.field_vector(n, f.velocity), primal) <= 0.0 {
                vm.set_field_vector(n, f.velocity, [0.0; 3]);
                break;
            }
        }
        if apply_gravity && half && on_ground_rule(self, vm) {
            let mut v = vm.field_vector(n, f.velocity);
            v[2] -= gravity * 0.5;
            vm.set_field_vector(n, f.velocity, v);
        }
        Ok((blocked, step_normal))
    }

    /// `SV_TestEntityPosition`: whether entity `n` moved by `offset` is
    /// in solid. When not, it is put there.
    fn test_position(&mut self, vm: &mut Vm, n: u32, offset: Vec3) -> bool {
        let f = self.fields;
        let mask = self.hit_mask(vm, n);
        let origin = vm.field_vector(n, f.origin);
        let at = math::add(origin, offset);
        let (mins, maxs) = (vm.field_vector(n, f.mins), vm.field_vector(n, f.maxs));
        let k = if vm.field_float(n, f.movetype) == movetype::FLY_WORLDONLY { kind::WORLDONLY } else { kind::NOMONSTERS };
        let t = self.trace(vm, at, mins, maxs, origin, k, n, mask);
        if t.start_contents & mask != 0 || t.trace.start_solid {
            return true;
        }
        let end = t.trace.end;
        if math::dot(math::sub(end, origin), math::sub(end, origin)) >= 0.0001 {
            let check = self.trace(vm, end, mins, maxs, end, kind::NOMONSTERS, n, mask);
            if check.trace.start_solid {
                self.print("SV_TestEntityPosition: trace.endpos detected to be in solid. NOT using it.");
            } else {
                vm.set_field_vector(n, f.origin, end);
            }
        }
        false
    }

    /// `SV_UnstickEntity`: out of solid by a unit, or up or down by up to
    /// a third of its height. False when it stays stuck.
    fn unstick(&mut self, vm: &mut Vm, n: u32) -> bool {
        const OFFSETS: [Vec3; 10] = [
            [0.0, 0.0, -1.0],
            [0.0, 0.0, 1.0],
            [-1.0, 0.0, 0.0],
            [1.0, 0.0, 0.0],
            [0.0, -1.0, 0.0],
            [0.0, 1.0, 0.0],
            [-1.0, -1.0, 0.0],
            [1.0, -1.0, 0.0],
            [-1.0, 1.0, 0.0],
            [1.0, 1.0, 0.0],
        ];
        /// Units up or down tried at most: a 355 unit tall entity's.
        const MAX_UNSTICK: i32 = 128;
        if !self.test_position(vm, n, [0.0; 3]) {
            return true;
        }
        for o in OFFSETS {
            if !self.test_position(vm, n, o) {
                self.link(vm, n);
                return true;
            }
        }
        let f = self.fields;
        let height = vm.field_vector(n, f.maxs)[2] - vm.field_vector(n, f.mins)[2];
        // (The engine has no limit: debris given the whole map's model, say,
        // would hang the server.)
        for i in 2..=((height * 0.36) as i32).min(MAX_UNSTICK) {
            for z in [-i, i] {
                if !self.test_position(vm, n, [0.0, 0.0, z as f32]) {
                    self.link(vm, n);
                    return true;
                }
            }
        }
        false
    }

    /// `SV_CheckContentsTransition`: the program's `contentstransition`
    /// when entity `n`'s Quake contents change to `contents`; whether it
    /// ran.
    fn contents_transition(&mut self, vm: &mut Vm, n: u32, contents: i32) -> Result<bool> {
        let f = self.fields;
        let old = vm.field_float(n, f.watertype);
        let function = vm.field_int(n, f.contentstransition);
        if old == contents as f32 || function == 0 {
            return Ok(false);
        }
        vm.set_float(crate::progs::OFS_PARM0, old);
        vm.set_float(crate::progs::OFS_PARM0 + 3, contents as f32);
        let g = self.globals;
        vm.set_int(g.self_ as usize, n as i32);
        vm.set_float(g.time as usize, self.time as f32);
        vm.execute(function as usize, self)?;
        Ok(true)
    }

    /// `SV_CheckWater`: `waterlevel` 0 to 3 (feet, waist, eyes) and
    /// `watertype`; whether the waist is under.
    pub fn check_water(&mut self, vm: &mut Vm, n: u32) -> Result<bool> {
        use supercontents as sc;
        let f = self.fields;
        let origin = vm.field_vector(n, f.origin);
        let (mins, maxs) = (vm.field_vector(n, f.mins), vm.field_vector(n, f.maxs));
        let mut point = [origin[0], origin[1], origin[2] + mins[2] + 1.0];
        let contents = self.point_contents(vm, point);
        let native = native_contents(contents);
        if vm.field_float(n, f.watertype) != 0.0 {
            self.contents_transition(vm, n, native)?;
        }
        vm.set_field_float(n, f.waterlevel, 0.0);
        vm.set_field_float(n, f.watertype, CONTENTS_EMPTY);
        let liquid = sc::WATER | sc::SLIME | sc::LAVA;
        if self.point_contents(vm, point) & liquid != 0 {
            vm.set_field_float(n, f.watertype, native as f32);
            vm.set_field_float(n, f.waterlevel, 1.0);
            point[2] = origin[2] + (mins[2] + maxs[2]) * 0.5;
            if self.point_contents(vm, point) & liquid != 0 {
                vm.set_field_float(n, f.waterlevel, 2.0);
                point[2] = origin[2] + vm.field_vector(n, f.view_ofs)[2];
                if self.point_contents(vm, point) & liquid != 0 {
                    vm.set_field_float(n, f.waterlevel, 3.0);
                }
            }
        }
        Ok(vm.field_float(n, f.waterlevel) > 1.0)
    }

    /// `SV_CheckWaterTransition` (`sv_gameplayfix_fixedcheckwatertransition`
    /// 1 or 0): `watertype` and `waterlevel` from the contents at the
    /// origin. The splash sound is not sent yet.
    fn check_water_transition(&mut self, vm: &mut Vm, n: u32) -> Result<()> {
        let f = self.fields;
        let contents = native_contents(self.point_contents(vm, vm.field_vector(n, f.origin)));
        let fixed = self.flag("sv_gameplayfix_fixedcheckwatertransition");
        if vm.field_float(n, f.watertype) == 0.0 {
            if !fixed {
                vm.set_field_float(n, f.watertype, contents as f32);
                vm.set_field_float(n, f.waterlevel, 1.0);
                return Ok(());
            }
        } else {
            self.contents_transition(vm, n, contents)?;
        }
        if contents <= CONTENTS_WATER {
            vm.set_field_float(n, f.watertype, contents as f32);
            vm.set_field_float(n, f.waterlevel, 1.0);
        } else {
            vm.set_field_float(n, f.watertype, CONTENTS_EMPTY);
            vm.set_field_float(n, f.waterlevel, if fixed { 0.0 } else { contents as f32 });
        }
        Ok(())
    }

    /// `SV_Physics_Toss`: `MOVETYPE_TOSS`, `BOUNCE`, `BOUNCEMISSILE`,
    /// `FLYMISSILE` and `FLY` (and `FLY_WORLDONLY`): gravity for the
    /// first two, then the move, bouncing or sliding off what it hits.
    /// Resting on the ground it stays, unless what holds it went away.
    fn physics_toss(&mut self, vm: &mut Vm, n: u32) -> Result<()> {
        let f = self.fields;
        let frame = self.frame_time as f32;
        if self.flags(vm, n) & FL_ONGROUND != 0 {
            let ground = vm.field_int(n, f.groundentity).max(0) as u32;
            if vm.field_vector(n, f.velocity)[2] >= 1.0 / 32.0 && self.flag("sv_gameplayfix_upwardvelocityclearsongroundflag") {
                self.set_flags(vm, n, self.flags(vm, n) - FL_ONGROUND);
            } else if ground == 0 || !self.flag("sv_gameplayfix_noairborncorpse") {
                return Ok(());
            } else if self.edicts[n as usize].suspended_in_air && self.is_free(ground) {
                vm.set_field_int(n, f.groundentity, 0);
                if self.flag("sv_gameplayfix_noairborncorpse_allowsuspendeditems") {
                    return Ok(());
                }
            } else {
                // Still touching what it rests on (DarkPlacesRM compares
                // the boxes sent to clients; these are the linked ones).
                let (a, b) = (&self.edicts[n as usize], &self.edicts[ground as usize]);
                if (0..3).all(|i| a.absmin[i] <= b.absmax[i] && a.absmax[i] >= b.absmin[i]) {
                    return Ok(());
                }
            }
        }
        self.edicts[n as usize].suspended_in_air = false;
        self.check_velocity(vm, n);
        let mt = vm.field_float(n, f.movetype);
        if mt == movetype::TOSS || mt == movetype::BOUNCE {
            let mut v = vm.field_vector(n, f.velocity);
            v[2] -= self.gravity(vm, n);
            vm.set_field_vector(n, f.velocity, v);
        }
        let angles = math::add(vm.field_vector(n, f.angles), math::scale(vm.field_vector(n, f.avelocity), frame));
        vm.set_field_vector(n, f.angles, angles);
        let slide = self.flag("sv_gameplayfix_slidemoveprojectiles");
        let mut time = frame;
        for _ in 0..MAX_CLIP_PLANES {
            if time <= 0.0 {
                break;
            }
            let push = math::scale(vm.field_vector(n, f.velocity), time);
            let (mut t, stayed) = self.push_entity(vm, n, push, true)?;
            if !stayed || self.is_free(n) {
                return Ok(());
            }
            if t.bmodel_start_solid && self.flag("sv_gameplayfix_unstickentities") {
                self.unstick(vm, n);
                let (t2, stayed) = self.push_entity(vm, n, push, true)?;
                if !stayed || self.is_free(n) {
                    return Ok(());
                }
                t = t2;
            }
            if t.trace.fraction == 1.0 {
                break;
            }
            time *= 1.0 - t.trace.fraction.min(1.0);
            let normal = t.trace.normal;
            let v = vm.field_vector(n, f.velocity);
            let rest = |e: &mut Engine, vm: &mut Vm, suspended: bool| {
                e.set_flags(vm, n, e.flags(vm, n) | FL_ONGROUND);
                vm.set_field_int(n, f.groundentity, t.ent.unwrap_or(0) as i32);
                e.edicts[n as usize].suspended_in_air |= suspended;
                vm.set_field_vector(n, f.velocity, [0.0; 3]);
                vm.set_field_vector(n, f.avelocity, [0.0; 3]);
            };
            let fly = |e: &mut Engine, vm: &mut Vm, time: &mut f32| {
                e.set_flags(vm, n, e.flags(vm, n) & !FL_ONGROUND);
                if !slide {
                    *time = 0.0;
                }
            };
            if mt == movetype::BOUNCEMISSILE {
                let bounce = match vm.field_float(n, f.bouncefactor) {
                    0.0 => 1.0,
                    b => b,
                };
                vm.set_field_vector(n, f.velocity, clip_velocity(v, normal, 1.0 + bounce));
                fly(self, vm, &mut time);
            } else if mt == movetype::BOUNCE {
                let bounce = match vm.field_float(n, f.bouncefactor) {
                    0.0 => 0.5,
                    b => b,
                };
                let stop = match vm.field_float(n, f.bouncestop) {
                    0.0 => 60.0 / 800.0,
                    s => s,
                };
                let v = clip_velocity(v, normal, 1.0 + bounce);
                vm.set_field_vector(n, f.velocity, v);
                let g = match vm.field_float(n, f.gravity) {
                    0.0 => 1.0,
                    g => g,
                };
                let d = if self.flag("sv_gameplayfix_grenadebouncedownslopes") { math::dot(normal, v).abs() } else { v[2] };
                if normal[2] > 0.7 && d < self.console.cvars.number("sv_gravity") * stop * g {
                    rest(self, vm, false);
                    time = 0.0;
                } else {
                    fly(self, vm, &mut time);
                }
            } else {
                vm.set_field_vector(n, f.velocity, clip_velocity(v, normal, 1.0));
                if normal[2] > 0.7 {
                    let on_brush = t.ent.is_some_and(|h| vm.field_float(h, f.solid) == solid::BSP);
                    rest(self, vm, on_brush);
                    time = 0.0;
                } else {
                    fly(self, vm, &mut time);
                }
            }
        }
        self.check_water_transition(vm, n)
    }

    /// `SV_Physics_Step`: a monster or a resting object falls when not
    /// on the ground (or when sent up); the landing sound is not sent
    /// yet, but `movetypesteplandevent` runs.
    fn physics_step(&mut self, vm: &mut Vm, n: u32) -> Result<()> {
        let f = self.fields;
        let flags = self.flags(vm, n);
        if flags & (FL_FLY | FL_SWIM) != 0 {
            return Ok(());
        }
        let backup = vm.field_vector(n, f.velocity);
        let frame = self.frame_time as f32;
        if flags & FL_ONGROUND != 0 {
            if backup[2] >= 1.0 / 32.0 && self.flag("sv_gameplayfix_upwardvelocityclearsongroundflag") {
                self.set_flags(vm, n, flags - FL_ONGROUND);
                self.check_velocity(vm, n);
                self.fly_move(vm, n, frame, true)?;
                self.link(vm, n);
                self.touch_triggers(vm, n)?;
                self.edicts[n as usize].water_force_update = true;
            }
        } else {
            let hit_sound = backup[2] < self.console.cvars.number("sv_gravity") * -0.1;
            self.check_velocity(vm, n);
            self.fly_move(vm, n, frame, true)?;
            self.link(vm, n);
            self.touch_triggers(vm, n)?;
            let function = vm.field_int(n, f.movetypesteplandevent);
            if hit_sound && self.flags(vm, n) & FL_ONGROUND != 0 && function != 0 && !self.is_free(n) {
                vm.set_vector(crate::progs::OFS_PARM0, backup);
                let g = self.globals;
                vm.set_int(g.self_ as usize, n as i32);
                vm.set_float(g.time as usize, self.time as f32);
                vm.execute(function as usize, self)?;
            }
            if let Some(e) = self.edicts.get_mut(n as usize) {
                e.water_force_update = true;
            }
        }
        Ok(())
    }

    /// `SV_Physics_Follow`: stay at `view_ofs` from `aiment`, turned with
    /// it from the angles it had (`punchangle`).
    fn physics_follow(&mut self, vm: &mut Vm, n: u32) {
        let f = self.fields;
        let e = vm.field_int(n, f.aiment).max(0) as u32;
        let (eo, ea) = (vm.field_vector(e, f.origin), vm.field_vector(e, f.angles));
        let (punch, ofs) = (vm.field_vector(n, f.punchangle), vm.field_vector(n, f.view_ofs));
        let origin = if ea == punch {
            math::add(eo, ofs)
        } else {
            let [vf, vr, vu] = math::angle_vectors([-punch[0], punch[1], punch[2]]);
            let v: Vec3 = std::array::from_fn(|i| ofs[0] * vf[i] + ofs[1] * vr[i] + ofs[2] * vu[i]);
            let [vf, vr, vu] = math::angle_vectors([-ea[0], ea[1], ea[2]]);
            [math::dot(v, vf) + eo[0], math::dot(v, vr) + eo[1], math::dot(v, vu) + eo[2]]
        };
        vm.set_field_vector(n, f.origin, origin);
        vm.set_field_vector(n, f.angles, math::add(ea, vm.field_vector(n, f.v_angle)));
        self.link(vm, n);
    }

    /// Whether the box `origin + mins..maxs` (what `mask` hits) starts in
    /// pusher `p` (`Collision_ClipToGenericEntity` with no move).
    fn inside_pusher(&self, vm: &Vm, p: u32, origin: Vec3, mins: Vec3, maxs: Vec3, mask: i32) -> bool {
        let f = self.fields;
        let po = vm.field_vector(p, f.origin);
        let t = match self.brush_of(vm, p) {
            Some(c) => c.trace_placed(po, vm.field_vector(p, f.angles), origin, origin, mins, maxs, |native| supercontents::from_map(native) & mask != 0),
            None if supercontents::BODY & mask != 0 => trace_box(math::add(po, vm.field_vector(p, f.mins)), math::add(po, vm.field_vector(p, f.maxs)), supercontents::BODY, origin, origin, mins, maxs),
            None => return false,
        };
        t.start_solid
    }

    /// `SV_PushMove`: move pusher `p` (a door, a platform) for `movetime`
    /// seconds, carrying what stands on it and pushing what is in its
    /// way. When something cannot be moved out of the way, everything
    /// goes back and the pusher's `blocked` runs.
    fn push_move(&mut self, vm: &mut Vm, p: u32, movetime: f32) -> Result<()> {
        let f = self.fields;
        let (vel, avel) = (vm.field_vector(p, f.velocity), vm.field_vector(p, f.avelocity));
        if vel == [0.0; 3] && avel == [0.0; 3] {
            vm.set_field_float(p, f.ltime, vm.field_float(p, f.ltime) + movetime);
            return Ok(());
        }
        let s = vm.field_float(p, f.solid);
        if s == solid::NOT || s == solid::TRIGGER {
            vm.set_field_vector(p, f.origin, math::add(vm.field_vector(p, f.origin), math::scale(vel, movetime)));
            vm.set_field_vector(p, f.angles, wrap_angles(math::add(vm.field_vector(p, f.angles), math::scale(avel, movetime))));
            vm.set_field_float(p, f.ltime, vm.field_float(p, f.ltime) + movetime);
            self.link(vm, p);
            return Ok(());
        }
        if !(solid::BBOX..=solid::CORPSE).contains(&s) {
            self.print(format!("SV_PushMove: entity #{p}, unrecognized solid type {s:.6}"));
            return Ok(());
        }
        let index = vm.field_float(p, f.modelindex) as i64;
        let Some(model) = usize::try_from(index).ok().filter(|&i| i >= 1).and_then(|i| self.models.get(i)).cloned() else {
            self.print(format!("SV_PushMove: entity #{p} has an invalid modelindex {:.6}", vm.field_float(p, f.modelindex)));
            return Ok(());
        };
        let owner = vm.field_int(p, f.owner);
        let angles0 = vm.field_vector(p, f.angles);
        let rotated = math::dot(angles0, angles0) + math::dot(avel, avel) > 0.0;
        let move1 = math::scale(vel, movetime);
        let move_angle = math::scale(avel, movetime);
        let (bmin, bmax) = if move_angle[0] != 0.0 || move_angle[2] != 0.0 {
            model.rotated
        } else if move_angle[1] != 0.0 {
            model.yaw
        } else {
            model.normal
        };
        let origin0 = vm.field_vector(p, f.origin);
        let mins: Vec3 = std::array::from_fn(|i| bmin[i] + origin0[i] - 1.0 + move1[i].min(0.0));
        let maxs: Vec3 = std::array::from_fn(|i| bmax[i] + origin0[i] + 1.0 + move1[i].max(0.0));
        // `AngleVectorsFLU` of the turn back.
        let [forward, right, up] = math::angle_vectors(move_angle.map(|x| -x));
        let left = right.map(|x| -x);
        let ltime0 = vm.field_float(p, f.ltime);
        vm.set_field_vector(p, f.origin, math::add(origin0, move1));
        if rotated {
            vm.set_field_vector(p, f.angles, math::add(angles0, move_angle));
        }
        vm.set_field_float(p, f.ltime, ltime0 + movetime);
        self.link(vm, p);
        let save_solid = s;
        let checks = if vm.field_float(p, f.movetype) == movetype::FAKEPUSH { Vec::new() } else { self.entities_in_box(mins, maxs) };
        let mut moved: Vec<u32> = Vec::new();
        for check in checks {
            if self.is_free(check) {
                continue;
            }
            let mt = vm.field_float(check, f.movetype);
            if [movetype::NONE, movetype::PUSH, movetype::FOLLOW, movetype::NOCLIP, movetype::FLY_WORLDONLY].contains(&mt) {
                continue;
            }
            if vm.field_int(check, f.owner) == p as i32 || owner == check as i32 || !self.meet(vm, p, check) {
                continue;
            }
            self.edicts[check as usize].water_force_update = true;
            let mask = self.hit_mask(vm, check);
            let on_pusher = self.flags(vm, check) & FL_ONGROUND != 0 && vm.field_int(check, f.groundentity) == p as i32;
            let (cmins, cmaxs) = (vm.field_vector(check, f.mins), vm.field_vector(check, f.maxs));
            if !on_pusher && !self.inside_pusher(vm, p, vm.field_vector(check, f.origin), cmins, cmaxs, mask) {
                continue;
            }
            let pivot: Vec3 = std::array::from_fn(|i| (cmins[i] + cmaxs[i]) * 0.5);
            let push = if rotated {
                let org = math::add(math::sub(vm.field_vector(check, f.origin), vm.field_vector(p, f.origin)), pivot);
                let org2 = [math::dot(org, forward), math::dot(org, left), math::dot(org, up)];
                math::add(math::sub(org2, org), move1)
            } else {
                move1
            };
            let e = &mut self.edicts[check as usize];
            e.moved_from = vm.field_vector(check, f.origin);
            e.moved_from_angles = vm.field_vector(check, f.angles);
            moved.push(check);
            if mt == movetype::PHYSICS {
                vm.set_field_vector(check, f.origin, math::add(vm.field_vector(check, f.origin), push));
                self.link(vm, check);
                self.touch_triggers(vm, check)?;
                continue;
            }
            // The pusher steps aside while the entity moves.
            vm.set_field_float(p, f.solid, solid::NOT);
            let (t, stayed) = self.push_entity(vm, check, push, true)?;
            let mut a = vm.field_vector(check, f.angles);
            a[1] += t.trace.fraction * move_angle[1];
            vm.set_field_vector(check, f.angles, a);
            vm.set_field_float(p, f.solid, save_solid);
            if !stayed {
                continue;
            }
            if vm.field_float(check, f.movetype) != movetype::WALK && (t.trace.fraction < 1.0 || vm.field_int(check, f.groundentity) != p as i32) {
                self.set_flags(vm, check, self.flags(vm, check) & !FL_ONGROUND);
            }
            let (cmins, cmaxs) = (vm.field_vector(check, f.mins), vm.field_vector(check, f.maxs));
            if self.inside_pusher(vm, p, vm.field_vector(check, f.origin), cmins, cmaxs, mask) {
                // Still in the way: a point entity may stay, a trigger
                // becomes a point; anything else blocks the pusher.
                if self.nudge_out(vm, check, pivot) {
                    self.push_entity(vm, check, [0.0; 3], true)?;
                    continue;
                }
                if cmins[0] == cmaxs[0] {
                    continue;
                }
                let cs = vm.field_float(check, f.solid);
                if cs == solid::NOT || cs == solid::TRIGGER {
                    vm.set_field_vector(check, f.mins, [0.0, 0.0, cmins[2]]);
                    vm.set_field_vector(check, f.maxs, [0.0, 0.0, cmins[2]]);
                    continue;
                }
                vm.set_field_vector(p, f.origin, origin0);
                vm.set_field_vector(p, f.angles, angles0);
                vm.set_field_float(p, f.ltime, ltime0);
                self.link(vm, p);
                for &m in &moved {
                    let e = self.edicts[m as usize];
                    vm.set_field_vector(m, f.origin, e.moved_from);
                    vm.set_field_vector(m, f.angles, e.moved_from_angles);
                    self.link(vm, m);
                }
                let blocked = vm.field_int(p, f.blocked);
                if blocked != 0 {
                    self.run_function(vm, blocked, p, check, self.time, "self.blocked")?;
                }
                break;
            }
            if !on_pusher {
                // Pushed out of the way, not carried: back where it was
                // pushed from, now that the pusher is past.
                self.push_entity(vm, check, push.map(|x| -x), true)?;
            }
        }
        vm.set_field_vector(p, f.angles, wrap_angles(vm.field_vector(p, f.angles)));
        Ok(())
    }

    /// `SV_NudgeOutOfSolid_PivotIsKnownGood`: grow a box from `pivot`
    /// (free of solid) to entity `n`'s, an axis side at a time, moving
    /// `n` off what each side meets. True when it fits.
    fn nudge_out(&mut self, vm: &mut Vm, n: u32, pivot: Vec3) -> bool {
        let f = self.fields;
        let mut origin = vm.field_vector(n, f.origin);
        let (mins, maxs) = (vm.field_vector(n, f.mins), vm.field_vector(n, f.maxs));
        let (mut good_min, mut good_max) = (pivot, pivot);
        let mask = self.hit_mask(vm, n);
        for bump in 0..6 {
            let axis = 2 - (bump >> 1);
            let up = bump & 1 == 1;
            let mut sub = 0;
            loop {
                let mut test = origin;
                test[axis] += if up { maxs[axis] - good_max[axis] } else { mins[axis] - good_min[axis] };
                let t = self.trace(vm, origin, good_min, good_max, test, kind::NOMONSTERS, n, mask);
                if t.bmodel_start_solid {
                    return false;
                }
                if t.trace.fraction >= 1.0 {
                    break;
                }
                if sub >= 10 {
                    return false;
                }
                sub += 1;
                let nudge = math::dot(t.trace.normal, math::sub(t.trace.end, test)) + 0.03125;
                origin = math::add(origin, math::scale(t.trace.normal, nudge));
            }
            if up {
                good_max[axis] = maxs[axis];
            } else {
                good_min[axis] = mins[axis];
            }
        }
        vm.set_field_vector(n, f.origin, origin);
        true
    }

    /// `SV_Physics_Pusher`: move until the think time (or the frame's
    /// end) in the pusher's own time (`ltime`), then think.
    fn physics_pusher(&mut self, vm: &mut Vm, p: u32) -> Result<()> {
        let f = self.fields;
        let old = vm.field_float(p, f.ltime);
        let think = vm.field_float(p, f.nextthink);
        let frame = self.frame_time as f32;
        let movetime = if think < old + frame { (think - old).max(0.0) } else { frame };
        if movetime != 0.0 {
            self.push_move(vm, p, movetime)?;
        }
        if think > old && think <= vm.field_float(p, f.ltime) {
            vm.set_field_float(p, f.nextthink, 0.0);
            let function = vm.field_int(p, f.think);
            self.run_function(vm, function, p, 0, self.time, "self.think")?;
        }
        Ok(())
    }

    /// `SV_Trace_Toss`: where entity `n`, thrown with its velocity,
    /// lands: up to 200 steps of 0.05 s (10 s), with half the gravity
    /// before and half after each step's trace, as DarkPlacesRM does. The
    /// entity is left as it was.
    pub fn trace_toss(&mut self, vm: &mut Vm, n: u32) -> TraceResult {
        let f = self.fields;
        let saved = [f.origin, f.velocity, f.angles, f.avelocity].map(|o| vm.field_vector(n, o));
        let gravity = match vm.field_float(n, f.gravity) {
            0.0 => 1.0,
            g => g,
        } * self.console.cvars.number("sv_gravity")
            * 0.025;
        let mask = self.hit_mask(vm, n);
        let mut t = TraceResult::miss(saved[0]);
        for _ in 0..200 {
            self.check_velocity(vm, n);
            let mut v = vm.field_vector(n, f.velocity);
            v[2] -= gravity;
            vm.set_field_vector(n, f.velocity, v);
            let a = math::add(vm.field_vector(n, f.angles), math::scale(vm.field_vector(n, f.avelocity), 0.05));
            vm.set_field_vector(n, f.angles, a);
            let origin = vm.field_vector(n, f.origin);
            let end = math::add(origin, math::scale(v, 0.05));
            t = self.trace(vm, origin, vm.field_vector(n, f.mins), vm.field_vector(n, f.maxs), end, kind::NORMAL, n, mask);
            vm.set_field_vector(n, f.origin, t.trace.end);
            v[2] -= gravity;
            vm.set_field_vector(n, f.velocity, v);
            if t.trace.fraction < 1.0 {
                break;
            }
        }
        for (o, v) in [f.origin, f.velocity, f.angles, f.avelocity].into_iter().zip(saved) {
            vm.set_field_vector(n, o, v);
        }
        t
    }

    /// `SV_CheckStuck`: a player in solid is moved out
    /// ([`Engine::unstick`]), else back to `oldorigin`; out of solid,
    /// `oldorigin` follows it.
    fn check_stuck(&mut self, vm: &mut Vm, n: u32) {
        let f = self.fields;
        if !self.test_position(vm, n, [0.0; 3]) {
            vm.set_field_vector(n, f.oldorigin, vm.field_vector(n, f.origin));
            return;
        }
        if self.unstick(vm, n) {
            return;
        }
        let back = math::sub(vm.field_vector(n, f.oldorigin), vm.field_vector(n, f.origin));
        if !self.test_position(vm, n, back) {
            vm.set_field_vector(n, f.origin, math::add(vm.field_vector(n, f.origin), back));
            self.link(vm, n);
        }
    }

    /// `SV_WallFriction`: running into a wall (`normal`) head-on slows
    /// the slide along it.
    fn wall_friction(&self, vm: &mut Vm, n: u32, normal: Vec3) {
        let f = self.fields;
        let [forward, _, _] = math::angle_vectors(vm.field_vector(n, f.v_angle));
        let d = math::dot(normal, forward) + 0.5;
        if d < 0.0 {
            let v = vm.field_vector(n, f.velocity);
            let side = math::sub(v, math::scale(normal, math::dot(normal, v)));
            vm.set_field_vector(n, f.velocity, [side[0] * (1.0 + d), side[1] * (1.0 + d), v[2]]);
        }
    }

    /// The origin, velocity, flags and ground of entity `n`, to undo a
    /// step that did not help.
    fn save_move(&self, vm: &Vm, n: u32) -> (Vec3, Vec3, f32, i32) {
        let f = self.fields;
        (vm.field_vector(n, f.origin), vm.field_vector(n, f.velocity), vm.field_float(n, f.flags), vm.field_int(n, f.groundentity))
    }

    fn restore_move(&self, vm: &mut Vm, n: u32, saved: (Vec3, Vec3, f32, i32)) {
        let f = self.fields;
        vm.set_field_vector(n, f.origin, saved.0);
        vm.set_field_vector(n, f.velocity, saved.1);
        vm.set_field_float(n, f.flags, saved.2);
        vm.set_field_int(n, f.groundentity, saved.3);
    }

    /// `SV_WalkMove`: a player's (or a flyer's) move for this frame with
    /// the velocity the program gave it: gravity unless swimming, the
    /// slide, the ground below, then, when a wall stopped it, the same
    /// move `sv_stepheight` higher (climbing stairs), kept only when it
    /// went further. `sv_gameplayfix_stepdown` (0) would also follow
    /// stairs down.
    pub fn walk_move(&mut self, vm: &mut Vm, n: u32) -> Result<()> {
        let f = self.fields;
        if self.frame_time <= 0.0 {
            return Ok(());
        }
        let frame = self.frame_time as f32;
        if self.flag("sv_gameplayfix_unstickplayers") {
            self.check_stuck(vm, n);
        }
        let swimming = self.check_water(vm, n)?;
        let apply_gravity = !swimming && vm.field_float(n, f.movetype) == movetype::WALK && self.flags(vm, n) & FL_WATERJUMP == 0;
        self.check_velocity(vm, n);
        let old_on_ground = self.flags(vm, n) & FL_ONGROUND != 0;
        let (start_origin, start_velocity) = (vm.field_vector(n, f.origin), vm.field_vector(n, f.velocity));
        let (mut clip, _) = self.fly_move(vm, n, frame, apply_gravity)?;
        // A floor just below counts as one (`downtracesupportsongroundflag`).
        if clip & 1 == 0 && self.flag("sv_gameplayfix_downtracesupportsongroundflag") {
            let o = vm.field_vector(n, f.origin);
            let mask = self.hit_mask(vm, n);
            let t = self.trace(vm, [o[0], o[1], o[2] + 1.0], vm.field_vector(n, f.mins), vm.field_vector(n, f.maxs), [o[0], o[1], o[2] - 1.0], self.move_kind(vm, n), n, mask);
            if t.trace.fraction < 1.0 && t.trace.normal[2] > 0.7 {
                clip |= 1;
            }
        }
        if clip & 1 == 0 {
            self.set_flags(vm, n, self.flags(vm, n) & !FL_ONGROUND);
        }
        self.check_velocity(vm, n);
        self.edicts[n as usize].mark = MARK_WAIT_FOR_SETORIGIN;
        self.link(vm, n);
        self.touch_triggers(vm, n)?;
        if self.edicts[n as usize].mark == MARK_SETORIGIN_CAUGHT {
            clip |= 8;
        }
        self.edicts[n as usize].mark = 0;
        if clip & 8 != 0 || self.flags(vm, n) & FL_WATERJUMP != 0 || self.flag("sv_nostep") || self.is_free(n) {
            return Ok(());
        }
        let original = self.save_move(vm, n);
        let step = self.console.cvars.number("sv_stepheight");
        let mt = vm.field_float(n, f.movetype);
        if clip & 2 != 0 {
            // Blocked by a wall: try the move again from a step higher.
            if start_velocity[0].abs() < 0.03125 && start_velocity[1].abs() < 0.03125 {
                return Ok(());
            }
            if mt != movetype::FLY {
                if mt != movetype::WALK {
                    return Ok(());
                }
                if !self.flag("sv_jumpstep") && !old_on_ground && vm.field_float(n, f.waterlevel) == 0.0 {
                    return Ok(());
                }
            }
            vm.set_field_vector(n, f.origin, start_origin);
            vm.set_field_vector(n, f.velocity, start_velocity);
            if !self.push_entity(vm, n, [0.0, 0.0, step], true)?.1 {
                return Ok(());
            }
            let mut v = vm.field_vector(n, f.velocity);
            v[2] = 0.0;
            vm.set_field_vector(n, f.velocity, v);
            let (clip2, wall) = self.fly_move(vm, n, frame, apply_gravity)?;
            let mut v = vm.field_vector(n, f.velocity);
            v[2] += start_velocity[2];
            vm.set_field_vector(n, f.velocity, v);
            if clip2 & 8 != 0 {
                return Ok(());
            }
            self.check_velocity(vm, n);
            self.link(vm, n);
            self.touch_triggers(vm, n)?;
            let o = vm.field_vector(n, f.origin);
            // Not further sideways: the first move stands.
            if clip2 != 0 && (original.0[1] - o[1]).abs() < 0.03125 && (original.0[0] - o[0]).abs() < 0.03125 {
                self.restore_move(vm, n, original);
                return Ok(());
            }
            if clip2 & 2 != 0
                && self.flag("sv_wallfriction")
                && let Some(normal) = wall
            {
                self.wall_friction(vm, n, normal);
            }
        } else if !self.flag("sv_gameplayfix_stepdown") || vm.field_float(n, f.waterlevel) >= 3.0 || start_velocity[2] >= 1.0 / 32.0 || !old_on_ground || self.flags(vm, n) & FL_ONGROUND != 0 {
            return Ok(());
        }
        // Back down the step: on a floor, or the first move stands.
        let (down, stayed) = self.push_entity(vm, n, [0.0, 0.0, -step + start_velocity[2] * frame], true)?;
        if !stayed {
            return Ok(());
        }
        if !(down.trace.fraction < 1.0 && down.trace.normal[2] > 0.7) {
            self.restore_move(vm, n, original);
        }
        self.check_velocity(vm, n);
        self.link(vm, n);
        self.touch_triggers(vm, n)
    }

    /// `SV_Physics_ClientEntity`: a player's think and move by its
    /// `movetype`, then its link and touches. While the client's moves
    /// run as they come (`run_moves` false), only the think is done here.
    fn physics_client(&mut self, vm: &mut Vm, n: u32, run_moves: bool) -> Result<()> {
        let f = self.fields;
        let frame = self.frame_time as f32;
        self.check_velocity(vm, n);
        let mt = vm.field_float(n, f.movetype);
        match mt {
            movetype::PUSH | movetype::FAKEPUSH => self.physics_pusher(vm, n)?,
            movetype::NONE => {
                let next = f64::from(vm.field_float(n, f.nextthink));
                if next > 0.0 && next <= self.time + self.frame_time {
                    self.run_think(vm, n)?;
                }
            }
            movetype::FOLLOW => {
                self.run_think(vm, n)?;
                if run_moves {
                    self.physics_follow(vm, n);
                }
            }
            movetype::NOCLIP => {
                self.run_think(vm, n)?;
                if run_moves {
                    self.check_water(vm, n)?;
                    let o = math::add(vm.field_vector(n, f.origin), math::scale(vm.field_vector(n, f.velocity), frame));
                    vm.set_field_vector(n, f.origin, o);
                    let a = math::add(vm.field_vector(n, f.angles), math::scale(vm.field_vector(n, f.avelocity), frame));
                    vm.set_field_vector(n, f.angles, a);
                }
            }
            movetype::STEP => {
                if run_moves {
                    self.physics_step(vm, n)?;
                }
                if self.run_think(vm, n)? {
                    let origin = vm.field_vector(n, f.origin);
                    let e = &mut self.edicts[n as usize];
                    if e.water_force_update || e.water_position != origin {
                        e.water_force_update = false;
                        e.water_position = origin;
                        self.check_water_transition(vm, n)?;
                    }
                }
            }
            movetype::WALK | movetype::FLY | movetype::FLY_WORLDONLY => {
                self.run_think(vm, n)?;
                if run_moves {
                    self.walk_move(vm, n)?;
                }
            }
            movetype::TOSS | movetype::BOUNCE | movetype::BOUNCEMISSILE | movetype::FLYMISSILE => {
                self.run_think(vm, n)?;
                if run_moves {
                    self.physics_toss(vm, n)?;
                }
            }
            movetype::PHYSICS => {
                self.run_think(vm, n)?;
            }
            _ if (movetype::USER_FIRST..=movetype::USER_LAST).contains(&mt) => {}
            _ => self.print(format!("SV_Physics_ClientEntity: bad movetype {}", mt as i32)),
        }
        self.check_velocity(vm, n);
        self.link(vm, n);
        self.touch_triggers(vm, n)?;
        self.check_velocity(vm, n);
        Ok(())
    }

    /// `SV_Physics_ClientEntity_NoThink`: the move alone, for a move a
    /// client sent ([`Engine::client_move_physics`]); thinks stay with
    /// the frames.
    fn physics_client_no_think(&mut self, vm: &mut Vm, n: u32) -> Result<()> {
        let f = self.fields;
        let frame = self.frame_time as f32;
        let mt = vm.field_float(n, f.movetype);
        match mt {
            // Pushes rely on thinks and cannot be predicted.
            movetype::PUSH | movetype::FAKEPUSH => self.print(format!("SV_Physics_ClientEntity_NoThink: bad movetype {}", mt as i32)),
            movetype::NONE | movetype::PHYSICS => {}
            movetype::FOLLOW => self.physics_follow(vm, n),
            movetype::NOCLIP => {
                let o = math::add(vm.field_vector(n, f.origin), math::scale(vm.field_vector(n, f.velocity), frame));
                vm.set_field_vector(n, f.origin, o);
                let a = math::add(vm.field_vector(n, f.angles), math::scale(vm.field_vector(n, f.avelocity), frame));
                vm.set_field_vector(n, f.angles, a);
            }
            movetype::STEP => self.physics_step(vm, n)?,
            movetype::WALK | movetype::FLY | movetype::FLY_WORLDONLY => self.walk_move(vm, n)?,
            movetype::TOSS | movetype::BOUNCE | movetype::BOUNCEMISSILE | movetype::FLYMISSILE => self.physics_toss(vm, n)?,
            _ if (movetype::USER_FIRST..=movetype::USER_LAST).contains(&mt) => {}
            _ => self.print(format!("SV_Physics_ClientEntity_NoThink: bad movetype {}", mt as i32)),
        }
        Ok(())
    }

    /// `SV_ClientThink`: the client's last move into its entity, then
    /// the program moves the player (`SV_PlayerPhysics`, when
    /// `sv_playerphysicsqc`; Rexuiz has it). The engine's own player
    /// movement, for programs without it, is not ported.
    fn client_think(&mut self, vm: &mut Vm, n: u32) -> Result<()> {
        self.apply_client_move(vm, n);
        self.check_velocity(vm, n);
        if self.flag("sv_playerphysicsqc")
            && let Some(physics) = vm.progs.function("SV_PlayerPhysics")
        {
            let g = self.globals;
            vm.set_float(g.time as usize, self.time as f32);
            vm.set_int(g.self_ as usize, n as i32);
            vm.execute(physics, self)?;
            self.check_velocity(vm, n);
            return Ok(());
        }
        self.engine_player_move(vm, n);
        Ok(())
    }

    /// `SV_ClientThink`'s own movement, for programs without
    /// `SV_PlayerPhysics` (or with `sv_playerphysicsqc 0`): the view
    /// kick decays, then a live player turns with its view (a third of
    /// the pitch, a roll from its side speed) and walks, flies or swims
    /// with the last move's speeds.
    fn engine_player_move(&mut self, vm: &mut Vm, n: u32) {
        let f = self.fields;
        let move_type = vm.field_float(n, f.movetype);
        if move_type == movetype::NONE {
            return;
        }
        let on_ground = self.flags(vm, n) & FL_ONGROUND != 0;
        let frame = self.frame_time as f32;
        // `DropPunchAngle`: 10 degrees and 20 units a second.
        for (field, rate) in [(f.punchangle, 10.0), (f.punchvector, 20.0)] {
            let v = vm.field_vector(n, field);
            let len = math::length(v);
            if len > 0.0 {
                let scale = (len - rate * frame).max(0.0) / len;
                vm.set_field_vector(n, field, v.map(|x| x * scale));
            }
        }
        if vm.field_float(n, f.health) <= 0.0 {
            return;
        }
        let cmd = self.clients[n as usize - 1].cmd.movement;
        let view = math::add(vm.field_vector(n, f.v_angle), vm.field_vector(n, f.punchangle));
        let mut angles = vm.field_vector(n, f.angles);
        angles[2] = self.calc_roll(angles, vm.field_vector(n, f.velocity)) * 4.0;
        if vm.field_float(n, f.fixangle) == 0.0 {
            angles[0] = -view[0] / 3.0;
            angles[1] = view[1];
        }
        vm.set_field_vector(n, f.angles, angles);
        if self.flags(vm, n) & FL_WATERJUMP != 0 {
            // `SV_WaterJump`: pushed along `movedir` until it ends.
            if self.time > f64::from(vm.field_float(n, f.teleport_time)) || vm.field_float(n, f.waterlevel) == 0.0 {
                let flags = self.flags(vm, n) & !FL_WATERJUMP;
                self.set_flags(vm, n, flags);
                vm.set_field_float(n, f.teleport_time, 0.0);
            }
            let (dir, mut v) = (vm.field_vector(n, f.movedir), vm.field_vector(n, f.velocity));
            v[0] = dir[0];
            v[1] = dir[1];
            vm.set_field_vector(n, f.velocity, v);
        } else if vm.field_float(n, f.waterlevel) >= 2.0 && move_type != movetype::NOCLIP {
            self.water_move(vm, n, view, cmd);
        } else {
            self.air_move(vm, n, cmd, on_ground);
        }
        self.check_velocity(vm, n);
    }

    /// `V_CalcRoll`: the lean, degrees, of a body moving sideways:
    /// `cl_rollangle` reached at `cl_rollspeed` units a second.
    fn calc_roll(&self, angles: Vec3, velocity: Vec3) -> f32 {
        let side = math::dot(velocity, math::angle_vectors(angles)[1]);
        let (most, speed) = (self.console.cvars.number("cl_rollangle"), self.console.cvars.number("cl_rollspeed"));
        let roll = if side.abs() < speed { side.abs() * most / speed } else { most };
        if side < 0.0 { -roll } else { roll }
    }

    /// `SV_WaterMove`: swimming along the view, sinking slowly without
    /// input, at 70 % of `sv_maxspeed`, against `sv_waterfriction`
    /// (`sv_friction` when negative).
    fn water_move(&mut self, vm: &mut Vm, n: u32, view: Vec3, cmd: Vec3) {
        let f = self.fields;
        let cvar = |name: &str| self.console.cvars.number(name);
        let [forward, right, _] = math::angle_vectors(view);
        let mut wish: Vec3 = std::array::from_fn(|i| forward[i] * cmd[0] + right[i] * cmd[1]);
        wish[2] += if cmd == [0.0; 3] { -60.0 } else { cmd[2] };
        let mut wish_speed = math::length(wish);
        let max_speed = cvar("sv_maxspeed");
        if wish_speed > max_speed {
            wish = wish.map(|x| x * max_speed / wish_speed);
            wish_speed = max_speed;
        }
        wish_speed *= 0.7;
        let mut velocity = vm.field_vector(n, f.velocity);
        let speed = math::length(velocity);
        let mut new_speed = 0.0;
        if speed != 0.0 {
            let friction = if cvar("sv_waterfriction") < 0.0 { cvar("sv_friction") } else { cvar("sv_waterfriction") };
            new_speed = (speed - self.frame_time as f32 * speed * friction).max(0.0);
            velocity = velocity.map(|x| x * new_speed / speed);
        }
        let add = wish_speed - new_speed;
        if wish_speed != 0.0 && add > 0.0 {
            let rate = if cvar("sv_wateraccelerate") < 0.0 { cvar("sv_accelerate") } else { cvar("sv_wateraccelerate") };
            let accel = (rate * wish_speed * self.frame_time as f32).min(add);
            let dir = math::normalize(wish);
            velocity = std::array::from_fn(|i| velocity[i] + accel * dir[i]);
        }
        vm.set_field_vector(n, f.velocity, velocity);
    }

    /// `SV_AirMove`: walking along the yaw only (Quake's slower walk
    /// while looking up or down is not kept), at most `sv_maxspeed`; no
    /// backing into a teleporter just left. Noclip takes the wished
    /// speed; on the ground, friction then `sv_accelerate`; in the air,
    /// `sv_airaccelerate` up to `sv_maxairspeed`.
    fn air_move(&mut self, vm: &mut Vm, n: u32, cmd: Vec3, on_ground: bool) {
        let f = self.fields;
        let cvar = |name: &str| self.console.cvars.number(name);
        let [forward, right, _] = math::angle_vectors([0.0, vm.field_vector(n, f.angles)[1], 0.0]);
        let mut forward_move = cmd[0];
        if self.time < f64::from(vm.field_float(n, f.teleport_time)) && forward_move < 0.0 {
            forward_move = 0.0;
        }
        let mut wish: Vec3 = std::array::from_fn(|i| forward[i] * forward_move + right[i] * cmd[1]);
        let move_type = vm.field_float(n, f.movetype);
        if move_type != movetype::WALK {
            wish[2] += cmd[2];
        }
        let dir = math::normalize(wish);
        let mut wish_speed = math::length(wish);
        let max_speed = cvar("sv_maxspeed");
        if wish_speed > max_speed {
            wish = wish.map(|x| x * max_speed / wish_speed);
            wish_speed = max_speed;
        }
        let frame = self.frame_time as f32;
        let mut velocity = vm.field_vector(n, f.velocity);
        if move_type == movetype::NOCLIP {
            velocity = wish;
        } else if on_ground {
            // `SV_UserFriction`: stronger over a ledge (`edgefriction`).
            let speed = velocity[0].hypot(velocity[1]);
            if speed != 0.0 {
                let origin = vm.field_vector(n, f.origin);
                let start = [origin[0] + velocity[0] / speed * 16.0, origin[1] + velocity[1] / speed * 16.0, origin[2] + vm.field_vector(n, f.mins)[2]];
                let stop = [start[0], start[1], start[2] - 34.0];
                let mask = self.hit_mask(vm, n);
                let over_edge = self.trace(vm, start, [0.0; 3], [0.0; 3], stop, kind::NOMONSTERS, n, mask).trace.fraction == 1.0;
                let friction = cvar("sv_friction") * if over_edge { cvar("edgefriction") } else { 1.0 };
                let control = speed.max(cvar("sv_stopspeed"));
                let new_speed = (speed - frame * control * friction).max(0.0) / speed;
                velocity = velocity.map(|x| x * new_speed);
            }
            // `SV_Accelerate`.
            let add = wish_speed - math::dot(velocity, dir);
            if add > 0.0 {
                let accel = (cvar("sv_accelerate") * frame * wish_speed).min(add);
                velocity = std::array::from_fn(|i| velocity[i] + accel * dir[i]);
            }
        } else {
            // `SV_AirAccelerate`.
            let air_dir = math::normalize(wish);
            let air_speed = math::length(wish).min(cvar("sv_maxairspeed"));
            let add = air_speed - math::dot(velocity, air_dir);
            if add > 0.0 {
                let rate = if cvar("sv_airaccelerate") < 0.0 { cvar("sv_accelerate") } else { cvar("sv_airaccelerate") };
                let speed = if cvar("sv_gameplayfix_q2airaccelerate") != 0.0 { air_speed } else { wish_speed };
                let accel = (rate * speed * frame).min(add);
                velocity = std::array::from_fn(|i| velocity[i] + accel * air_dir[i]);
            }
        }
        vm.set_field_vector(n, f.velocity, velocity);
    }

    /// Take a `fixangle` the program set, for the client.
    fn take_fixangle(&mut self, vm: &mut Vm, n: u32) {
        let f = self.fields;
        if vm.field_float(n, f.fixangle) != 0.0 {
            self.clients[n as usize - 1].fixangle = Some(vm.field_vector(n, f.angles));
            vm.set_field_float(n, f.fixangle, 0.0);
        }
    }

    /// `SV_Physics_ClientMove`: one move a predicting client sent, run
    /// when it comes, for its own length ([`Engine::frame_time`]):
    /// `SV_ClientThink`, `PlayerPreThink` and `PlayerPostThink` (with
    /// `frametime` 0), the move between them.
    pub fn client_move_physics(&mut self, vm: &mut Vm, n: u32) -> Result<()> {
        let g = self.globals;
        let frame = self.frame_time as f32;
        vm.set_float(g.frametime as usize, frame);
        self.client_think(vm, n)?;
        for (name, run_move) in [("PlayerPreThink", true), ("PlayerPostThink", false)] {
            vm.set_float(g.time as usize, self.time as f32);
            vm.set_float(g.frametime as usize, 0.0);
            vm.set_int(g.self_ as usize, n as i32);
            vm.execute(vm.progs.function(name).with_context(|| format!("QC function {name} is missing"))?, self)?;
            vm.set_float(g.frametime as usize, frame);
            if run_move {
                self.check_velocity(vm, n);
                self.physics_client_no_think(vm, n)?;
            }
        }
        self.take_fixangle(vm, n);
        Ok(())
    }

    /// One player's part of a frame (`SV_Physics_ClientEntity_PreThink`,
    /// `SV_Physics_ClientEntity`, `_PostThink`, as
    /// `sv_gameplayfix_consistentplayerprethink` 0 runs them): the
    /// client's move (unless its moves run as they come), `PlayerPreThink`,
    /// the think and move, `PlayerPostThink`. Nothing for a client still
    /// joining. A `fixangle` the program set is taken for the client.
    fn player_frame(&mut self, vm: &mut Vm, n: u32) -> Result<()> {
        let slot = n as usize - 1;
        if !self.clients[slot].begun {
            self.clients[slot].cmd = crate::net::UserCmd::default();
            return Ok(());
        }
        self.check_velocity(vm, n);
        let run_moves = self.clients[slot].clmovement_inputtimeout <= 0.0;
        if run_moves {
            self.client_think(vm, n)?;
            self.clients[slot].cmd.time += self.frame_time;
        }
        self.check_velocity(vm, n);
        let pre = vm.progs.function("PlayerPreThink").map_or(0, |x| x as i32);
        self.run_function(vm, pre, n, 0, self.time, "PlayerPreThink")?;
        self.check_velocity(vm, n);
        self.physics_client(vm, n, run_moves)?;
        self.check_velocity(vm, n);
        let post = vm.progs.function("PlayerPostThink").map_or(0, |x| x as i32);
        self.run_function(vm, post, n, 0, self.time, "PlayerPostThink")?;
        self.check_velocity(vm, n);
        self.take_fixangle(vm, n);
        let c = &mut self.clients[slot];
        c.clmovement_inputtimeout = if c.clmovement_inputtimeout > self.frame_time { c.clmovement_inputtimeout - self.frame_time } else { 0.0 };
        Ok(())
    }

    /// `SV_Physics_Entity`: think and move a non-player entity by its
    /// `movetype`.
    pub fn physics_entity(&mut self, vm: &mut Vm, n: u32) -> Result<()> {
        let f = self.fields;
        let e = &mut self.edicts[n as usize];
        let run = e.moved;
        e.moved = true;
        if !run && self.console.cvars.number("sv_gameplayfix_delayprojectiles") > 0.0 {
            return Ok(());
        }
        let frame = self.frame_time as f32;
        let mt = vm.field_float(n, f.movetype);
        match mt {
            movetype::PUSH | movetype::FAKEPUSH => self.physics_pusher(vm, n)?,
            movetype::NONE => {
                let next = f64::from(vm.field_float(n, f.nextthink));
                if next > 0.0 && next <= self.time + self.frame_time {
                    self.run_think(vm, n)?;
                }
            }
            movetype::FOLLOW => {
                if self.run_think(vm, n)? {
                    self.physics_follow(vm, n);
                }
            }
            movetype::NOCLIP => {
                if self.run_think(vm, n)? {
                    self.check_water(vm, n)?;
                    let o = math::add(vm.field_vector(n, f.origin), math::scale(vm.field_vector(n, f.velocity), frame));
                    vm.set_field_vector(n, f.origin, o);
                    let a = math::add(vm.field_vector(n, f.angles), math::scale(vm.field_vector(n, f.avelocity), frame));
                    vm.set_field_vector(n, f.angles, a);
                }
                self.link(vm, n);
            }
            movetype::STEP => {
                self.physics_step(vm, n)?;
                if self.run_think(vm, n)? {
                    let origin = vm.field_vector(n, f.origin);
                    let e = &mut self.edicts[n as usize];
                    if e.water_force_update || e.water_position != origin {
                        e.water_force_update = false;
                        e.water_position = origin;
                        self.check_water_transition(vm, n)?;
                    }
                }
            }
            movetype::WALK => {
                if self.run_think(vm, n)? {
                    self.walk_move(vm, n)?;
                }
            }
            movetype::TOSS | movetype::BOUNCE | movetype::BOUNCEMISSILE | movetype::FLYMISSILE | movetype::FLY | movetype::FLY_WORLDONLY => {
                if self.run_think(vm, n)? {
                    self.physics_toss(vm, n)?;
                }
            }
            movetype::PHYSICS => {
                if self.run_think(vm, n)? {
                    self.link(vm, n);
                    self.touch_triggers(vm, n)?;
                }
            }
            _ if (movetype::USER_FIRST..=movetype::USER_LAST).contains(&mt) => {}
            _ => self.print(format!("SV_Physics: bad movetype {}", mt as i32)),
        }
        Ok(())
    }
}

impl Server {
    /// `SV_Physics`: run one frame of `frame_time` seconds: the console
    /// buffer, `StartFrame`,
    /// the retouches `force_retouch` asks for, the players' thinks and
    /// moves (the bots'; people's with step 3), every other entity's
    /// think and move,
    /// `EndFrame`, then the time moves on. An error is the program's
    /// (`Host_Error`): the map should end.
    pub fn frame(&mut self, frame_time: f64) -> Result<()> {
        // `Cbuf_Execute` each host frame: what `localcmd` queued. A map
        // change it runs starts the new map's first frame. A paused game
        // (or one loaded, waiting for its players) does not move. Web
        // answers and downloads come first, as the engine's `Curl_Run`.
        if let Err(e) = self.web_frame() {
            self.engine.print(format!("URI_Get_Callback: {e:#}\n"));
        }
        self.run_console();
        if self.engine.paused {
            return Ok(());
        }
        self.physics(frame_time)
    }

    /// `SV_Physics` alone, without the console (the frames a new map
    /// settles with, `sv_init_frame_count`).
    pub fn physics(&mut self, frame_time: f64) -> Result<()> {
        let Self { vm, engine: e, .. } = self;
        let g = e.globals;
        crate::rules::set_modes(vm, &e.console.cvars);
        for line in std::mem::take(&mut vm.rule_log) {
            e.print(format!("{line}\n"));
        }
        e.frame_time = frame_time;
        vm.set_float(g.frametime as usize, frame_time as f32);
        match vm.progs.function("StartFrame") {
            Some(start) => e.run_function(vm, start as i32, 0, 0, e.time, "StartFrame")?,
            None => bail!("QC function StartFrame is missing"),
        }
        let retouch = g.force_retouch != u32::MAX && vm.float(g.force_retouch as usize) > 0.0;
        if retouch {
            for n in 1..e.num_edicts {
                if !e.is_free(n) {
                    e.touch_triggers(vm, n)?;
                }
            }
        }
        for n in 1..=e.max_clients {
            if e.clients.get(n as usize - 1).is_some_and(|c| c.active) && !e.is_free(n) {
                e.player_frame(vm, n)?;
            }
        }
        if !e.flag("sv_freezenonclients") {
            let mut n = e.max_clients + 1;
            while n < e.num_edicts {
                if !e.is_free(n) {
                    e.physics_entity(vm, n)?;
                }
                n += 1;
            }
            // `sv_gameplayfix_delayprojectiles` below 0: what spawned in
            // this frame moves in it too.
            if e.console.cvars.number("sv_gameplayfix_delayprojectiles") < 0.0 {
                for n in e.max_clients + 1..e.num_edicts {
                    if !e.edicts[n as usize].moved && !e.is_free(n) {
                        e.physics_entity(vm, n)?;
                    }
                }
            }
        }
        if retouch {
            let r = vm.float(g.force_retouch as usize);
            vm.set_float(g.force_retouch as usize, (r - 1.0).max(0.0));
        }
        if let Some(end) = vm.progs.function("EndFrame") {
            e.run_function(vm, end as i32, 0, 0, e.time, "EndFrame")?;
        }
        // The last entities, freed long enough, are given back.
        while e.num_edicts > e.max_clients + 1 && e.reusable(e.num_edicts - 1) {
            e.num_edicts -= 1;
        }
        if !e.flag("sv_freezenonclients") {
            e.time += frame_time;
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn clipping_slides_along_the_plane_and_bounces() {
        let floor = [0.0, 0.0, 1.0];
        assert_eq!(clip_velocity([100.0, 0.0, -50.0], floor, 1.0), [100.0, 0.0, 0.0]);
        assert_eq!(clip_velocity([100.0, 0.0, -50.0], floor, 1.5), [100.0, 0.0, 25.0]);
        // Tiny leftovers stop.
        assert_eq!(clip_velocity([0.05, 0.0, -1.0], floor, 1.0), [0.0, 0.0, 0.0]);
    }

    #[test]
    fn contents_map_to_quake_ones() {
        use supercontents as sc;
        assert_eq!(native_contents(0), -1);
        assert_eq!(native_contents(sc::SOLID | sc::WATER), -2);
        assert_eq!(native_contents(sc::BODY), -2);
        assert_eq!(native_contents(sc::CORPSE), -1);
        assert_eq!(native_contents(sc::LAVA | sc::WATER), -5);
        assert_eq!(native_contents(sc::WATER), -3);
    }

    #[test]
    fn curl_loads_the_named_pack() {
        let words = |s: &str| s.split(' ').map(String::from).collect::<Vec<_>>();
        use crate::server::curl_cached_pack as pack;
        assert_eq!(pack(&words("curl --pak zzz-rexdlc_flak.pk3")).as_deref(), Some("zzz-rexdlc_flak.pk3"));
        assert_eq!(pack(&words("curl --pak https://host/dlc/zzz-rexdlc_flak.pk3?x=1")).as_deref(), Some("zzz-rexdlc_flak.pk3"));
        assert_eq!(pack(&words("curl https://host/file.txt")), None);
        assert_eq!(pack(&words("curl --info")), None);
    }

    #[test]
    fn angles_wrap_into_a_turn() {
        assert_eq!(wrap_angles([370.0, -10.0, 0.0]), [10.0, 350.0, 0.0]);
    }
}
