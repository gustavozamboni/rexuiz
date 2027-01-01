//! Predicting your own movement on a server, as Rexuiz's client QuakeC
//! does in `physics_view_origin` (`1vs1/qcsrc/client/physics.qc`): the
//! server sends, in its `NET_CSQC_PHYSICS` entity, its movement settings
//! and your state after the last input it ran; the client starts from
//! that state and runs its own copy of the player physics
//! ([`crate::player`]) over every input sent since, so the view answers
//! the keys at once instead of a round trip later.
//!
//! Observers fly through walls as the server moves them (noclip).
//! In a vehicle (a car, an aircraft, a spiderbot: the server sends its
//! driver a physics entity of its own), nothing is predicted: the view
//! follows the server, which drives the vehicle from your inputs and
//! puts you at its chase camera (`vehicle_adjust_player_position`).
//! Not ported yet, against the QuakeC: ladders, the CPMA double jump, the
//! vehicles' own prediction and other `physics_plug` hooks, and the
//! settings the viewer's physics does not have (air stop and strafe
//! acceleration, air control, Warsow bunny hopping).

use crate::client::MoveCmd;
use crate::csqc::{Entity, Value};
use crate::player::{self, Params, Player};
use glam::Vec3;

/// `NET_CSQC_PHYSICS`.
pub const KIND: i32 = 17;
/// `NET_CSQC_PHYSICS_SPIDERBOT`, `_AIRCRAFT` and `_CAR`: you drive one.
pub const VEHICLE_KINDS: std::ops::RangeInclusive<i32> = 20..=22;
/// `FLAG_ONGROUND` (`VM_FL_ONGROUND`).
const FLAG_ONGROUND: f32 = 512.0;
/// `FLAG_FLY` and `FLAG_SWIM` (noclip) of the start flags.
const FLAG_FLY: i32 = 1;
const FLAG_SWIM: i32 = 2;
/// `VM_MOVETYPE_NONE`, `VM_MOVETYPE_FOLLOW`: not predicted.
const MOVETYPE_NONE: i32 = 0;
const MOVETYPE_FOLLOW: i32 = 12;
/// `+jump` and `+crouch` in the buttons (`input_buttons & 2`, `& 16`).
const BUTTON_JUMP: u32 = 2;
const BUTTON_CROUCH: u32 = 16;

/// Your state after the last input the server ran (`physics_start_*`).
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct Start {
    pub origin: Vec3,
    pub velocity: Vec3,
    /// `physics_start_flags`: `FLAG_FLY` 1, `FLAG_SWIM` 2 (noclip, as
    /// observers move), `FLAG_ONGROUND` 512...
    pub flags: i32,
    pub on_ground: bool,
    pub crouched: bool,
    /// Seconds left of a teleport's lock, negative when none.
    pub teleport_time: f32,
    /// `physics_maxspeedmod`, 1 without a speed powerup.
    pub max_speed_mod: f32,
    /// `physics_movetype` when sent; -1 stands for the default,
    /// `VM_MOVETYPE_QCWALK`, the QuakeC's own walking.
    pub movetype: i32,
    /// `physics_gravity_factor`.
    pub gravity_factor: f32,
    /// `physics_skimming_start`: seconds of skimming left, 0 when not.
    pub skimming: f32,
    /// `physics_lastwj`: seconds before the next jump off the same wall.
    pub last_wj: f32,
    /// `physics_jump_velocity_factor`, 1 without a powerup.
    pub jump_velocity_factor: f32,
}

/// The lift you stand on (`physics_ground_*`), at its last two updates.
#[derive(Debug, Clone, Copy, PartialEq)]
struct Ground {
    /// The lift's entity and its teleport bit: another one starts anew.
    id: (f32, f32),
    origin: Vec3,
    angles: Vec3,
    time: f64,
    old_origin: Vec3,
    old_angles: Vec3,
    old_time: f64,
    /// `physics_ground_rotation`: how far its turn since the older update
    /// moved you.
    rotation: Vec3,
}

/// `g_physics_fixed`'s step, in seconds.
const FIXED_STEP: f32 = 0.008;
/// `FLAG_JUMPRELEASED` of the start flags.
const FLAG_JUMPRELEASED: i32 = 4096;

/// What the server's physics entity told so far.
#[derive(Debug, Clone, Default)]
pub struct NetPhysics {
    /// The movement settings (`sendflags & 1`), once sent.
    pub params: Option<Params>,
    /// Eye heights over the origin, standing and crouched
    /// (`stand_view_ofs`, `crouch_view_ofs`; `sendflags & 2`).
    pub view_heights: Option<(f32, f32)>,
    /// The state to predict from (`sendflags & 4`), once sent.
    pub start: Option<Start>,
    /// The CSQC entity number of the vehicle you drive (its physics
    /// entity, which only its driver gets), while you are in one.
    pub vehicle: Option<u32>,
    /// `g_physics_fixed`: the server moves players by whole steps of 8 ms.
    fixed: bool,
    /// `physics_start_frametime_accumulator`: the time the server has not
    /// run yet with that step. Kept when an update leaves it out.
    leftover: f32,
    ground: Option<Ground>,
    /// `physics_was_teleported`: the next height is taken as it is.
    teleported: bool,
    /// `physics_stair_smoothz`: the height last shown.
    stair_z: f32,
}

fn float(e: &Entity, name: &str) -> Option<f32> {
    match e.get(name)? {
        Value::Float(f) => Some(*f),
        Value::Int(i) => Some(*i as f32),
        _ => None,
    }
}

fn vector(e: &Entity, name: &str) -> Option<Vec3> {
    match e.get(name)? {
        Value::Vector(v) => Some(Vec3::from(*v)),
        _ => None,
    }
}

impl NetPhysics {
    /// `physics_read`: take what an update of the physics entity carries,
    /// at the client clock `now`.
    pub fn absorb(&mut self, e: &Entity, now: f64) {
        if e.kind != KIND {
            return;
        }
        let f = float(e, "sendflags").unwrap_or(0.0) as i32;
        if f & 1 != 0 {
            let mut p = self.params.unwrap_or_default();
            let set = |v: &mut f32, name: &str| {
                if let Some(x) = float(e, name) {
                    *v = x;
                }
            };
            set(&mut p.step_height, "sv_stepheight");
            set(&mut p.step_air_slowdown, "g_stepairslowdown");
            set(&mut p.gravity, "sv_gravity");
            set(&mut p.max_air_speed, "sv_maxairspeed");
            set(&mut p.max_speed, "sv_maxspeed");
            set(&mut p.friction, "sv_friction");
            set(&mut p.accelerate, "sv_accelerate");
            set(&mut p.air_accelerate, "sv_airaccelerate");
            set(&mut p.air_accel_sideways_friction, "sv_airaccel_sideways_friction");
            set(&mut p.air_accel_qw, "sv_airaccel_qw");
            set(&mut p.stop_speed, "sv_stopspeed");
            set(&mut p.jump_velocity, "sv_jumpvelocity");
            set(&mut p.water_jump_velocity, "sv_waterjumpvelocity");
            set(&mut p.water_friction, "g_waterfriction");
            set(&mut p.water_accelerate, "g_wateraccelerate");
            set(&mut p.max_water_speed, "g_maxwaterspeed");
            set(&mut p.skimming_time, "g_skimming_time");
            // The switches travel as a float: its integer bits.
            let switches = float(e, "switches").unwrap_or(0.0) as i64;
            p.walljump = switches & 32 != 0;
            p.dodging = switches & 64 != 0;
            p.doublejump = switches & 8_388_608 != 0;
            p.pogostick = switches & 4 != 0;
            self.fixed = switches & 131_072 != 0;
            // The second switches byte.
            let switches2 = float(e, "switches2").unwrap_or(0.0) as i64;
            p.water_friction_use_waterlevel = switches2 & 128 != 0;
            set(&mut p.walljump_delay, "g_walljump_delay");
            set(&mut p.walljump_delay_other_plane, "g_walljump_delay_other_plane");
            set(&mut p.walljump_force, "g_walljump_force");
            set(&mut p.walljump_velocity_xy_factor, "g_walljump_velocity_xy_factor");
            set(&mut p.walljump_velocity_z_factor, "g_walljump_velocity_z_factor");
            set(&mut p.walljump_velocity_reflection, "g_walljump_velocity_reflection");
            set(&mut p.walljump_other_plane_cos, "g_walljump_other_plane_cos");
            set(&mut p.dodging_horiz_speed, "g_dodging_horiz_speed");
            set(&mut p.dodging_up_speed, "g_dodging_up_speed");
            set(&mut p.dodging_delay, "g_dodging_delay");
            set(&mut p.doublejump_speed, "g_doublejump_speed");
            self.params = Some(p);
        }
        if f & 2 != 0
            && let (Some(stand), Some(crouch)) = (vector(e, "stand_view_ofs"), vector(e, "crouch_view_ofs"))
        {
            self.view_heights = Some((stand.z, crouch.z));
        }
        if f & 4 != 0 {
            let flags = float(e, "physics_start_flags").unwrap_or(0.0);
            self.start = Some(Start {
                origin: vector(e, "physics_start_origin").unwrap_or_default(),
                velocity: vector(e, "pmove_velocity").unwrap_or_default(),
                flags: flags as i32,
                on_ground: (flags as i32) & (FLAG_ONGROUND as i32) != 0,
                crouched: f & 256 != 0,
                teleport_time: if f & 4096 != 0 { float(e, "physics_start_teleport_time").unwrap_or(-1.0) } else { -1.0 },
                max_speed_mod: if f & 512 != 0 { float(e, "physics_maxspeedmod").unwrap_or(1.0) } else { 1.0 },
                movetype: if f & 1024 != 0 { float(e, "physics_movetype").unwrap_or(0.0) as i32 } else { -1 },
                gravity_factor: if f & 2048 != 0 { float(e, "physics_gravity_factor").unwrap_or(1.0) } else { 1.0 },
                // Sent only while skimming (the second flags' bit 1).
                skimming: float(e, "physics_skimming_start").unwrap_or(0.0),
                last_wj: float(e, "physics_lastwj").unwrap_or(0.0),
                jump_velocity_factor: float(e, "physics_jump_velocity_factor").unwrap_or(1.0),
            });
            self.teleported |= f & 4096 != 0;
            if let Some(t) = float(e, "physics_start_frametime_accumulator") {
                self.leftover = t;
            }
            self.ground = float(e, "ground_ent").map(|entity| {
                let id = (entity, float(e, "ground_teleport_bit").unwrap_or(0.0));
                let (origin, angles) = (vector(e, "physics_ground_origin").unwrap_or_default(), vector(e, "physics_ground_angles").unwrap_or_default());
                let (old_origin, old_angles, old_time) = self.ground.filter(|g| g.id == id).map_or((origin, angles, now), |g| (g.origin, g.angles, g.time));
                let axes = |a: Vec3| rexuiz_assets::math::angle_vectors(a.into()).map(Vec3::from);
                let maxs = if f & 256 != 0 { player::CROUCH_MAXS } else { player::STAND_MAXS };
                let middle = Vec3::Z * 0.5 * (maxs.z + player::STAND_MINS.z);
                let v = self.start.map_or(origin, |s| s.origin) + middle - origin;
                let (new, old) = (axes(angles), axes(old_angles));
                let rotation = old[0] * new[0].dot(v) + old[1] * new[1].dot(v) + old[2] * new[2].dot(v) - v;
                Ground { id, origin, angles, time: now, old_origin, old_angles, old_time, rotation }
            });
        }
    }

    /// `physics_view_origin`: your predicted eye position, from the
    /// server's state after input `server_sequence`, running each command
    /// from the next one to `client_sequence` that is still kept (`None`
    /// when there is nothing to predict from, as `physics_predicted`),
    /// and whether you stand on the ground there. `now` is the client
    /// clock, for the lift you stand on.
    pub fn predict(
        &self,
        server_sequence: u32,
        client_sequence: u32,
        command: impl Fn(u32) -> Option<MoveCmd>,
        env: &player::Env,
        now: f64,
    ) -> Option<(Vec3, bool)> {
        let (params, start) = (self.params?, self.start?);
        if self.vehicle.is_some() {
            return None;
        }
        if server_sequence == 0 || client_sequence == 0 || start.movetype == MOVETYPE_NONE || start.movetype == MOVETYPE_FOLLOW {
            return None;
        }
        // `maxspd_mod` scales the top speed and the acceleration.
        let params = Params {
            max_speed: params.max_speed * start.max_speed_mod,
            accelerate: params.accelerate * start.max_speed_mod,
            gravity: params.gravity * start.gravity_factor,
            jump_velocity: params.jump_velocity * start.jump_velocity_factor,
            ..params
        };
        let mut p = Player::new(start.origin);
        p.velocity = start.velocity;
        p.on_ground = start.on_ground;
        p.crouched = start.crouched;
        p.teleport_time = start.teleport_time;
        p.skimming = start.skimming;
        p.last_wj = start.last_wj;
        p.jump_released = start.flags & FLAG_JUMPRELEASED != 0;
        if let Some(g) = &self.ground
            && (g.origin != g.old_origin || g.angles != g.old_angles)
        {
            // Where the lift is now, between its two updates; then down
            // onto it, or up out of it.
            let span = g.time - g.old_time;
            let f = if span > 0.0 { ((now - g.old_time) / span).max(0.0) as f32 } else { 1.0 };
            let current = g.old_origin * (1.0 - f) + g.origin * f;
            p.origin = start.origin - (g.origin - current) + g.rotation * (1.0 - f);
            let (mins, maxs, step) = (player::STAND_MINS, p.maxs(), Vec3::Z * 8.0);
            let mut t = (env.trace)(p.origin, p.origin - step, mins, maxs);
            if t.start_solid {
                t = (env.trace)(p.origin + step, p.origin, mins, maxs);
            }
            if !t.start_solid && t.fraction < 1.0 {
                p.origin = t.end.into();
            }
        }
        let frame = |p: &mut Player, cmd: &MoveCmd, dt: f32| {
            let input = player::Input {
                forward: cmd.moves[0],
                side: cmd.moves[1],
                yaw: cmd.angles[1].to_radians(),
                pitch: (-cmd.angles[0]).to_radians(),
                jump: cmd.buttons & BUTTON_JUMP != 0,
                crouch: cmd.buttons & BUTTON_CROUCH != 0,
                ..player::Input::default()
            };
            if start.flags & (FLAG_FLY | FLAG_SWIM) != 0 {
                p.free_frame(Vec3::from(cmd.angles), cmd.moves, dt, &params, start.flags & FLAG_SWIM != 0, env.trace);
            } else {
                p.frame(&input, dt, &params, env);
            }
        };
        let mut left = self.leftover;
        let mut last = None;
        for sequence in server_sequence + 1..=client_sequence {
            let Some(cmd) = command(sequence) else { break };
            if self.fixed {
                // `physics_player`: whole steps, the rest for later.
                left += cmd.frametime;
                while left >= FIXED_STEP {
                    frame(&mut p, &cmd, FIXED_STEP);
                    left -= FIXED_STEP;
                }
            } else {
                frame(&mut p, &cmd, cmd.frametime);
            }
            last = Some(cmd);
        }
        // What is left moves the view all the same, or it would advance by
        // jerks of 8 ms.
        if left > 0.0
            && let Some(cmd) = last
        {
            frame(&mut p, &cmd, left);
        }
        let eye = match self.view_heights {
            Some((stand, crouch)) => p.origin + Vec3::Z * if p.crouched { crouch } else { stand },
            None => p.eye(),
        };
        Some((eye, p.on_ground))
    }

    /// `cl_stairsmoothspeed`: on the ground, the height of the predicted
    /// `eye` follows steps at `speed` units a second (0: at once), never
    /// more than a step behind. `dt` is the frame's seconds.
    pub fn smooth_stairs(&mut self, mut eye: Vec3, on_ground: bool, speed: f32, dt: f32) -> Vec3 {
        if speed == 0.0 {
            return eye;
        }
        let teleported = std::mem::take(&mut self.teleported) || self.start.is_some_and(|s| s.teleport_time > 0.0);
        if on_ground && !teleported && self.ground.is_none() {
            let step = self.params.map_or(0.0, |p| p.step_height);
            eye.z = if eye.z > self.stair_z { (self.stair_z + dt * speed).min(eye.z).max(eye.z - step) } else { (self.stair_z - dt * speed).max(eye.z).min(eye.z + step) };
        }
        self.stair_z = eye.z;
        eye
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use rexuiz_assets::collision::Trace;

    fn physics_entity(fields: Vec<(&str, Value)>) -> Entity {
        Entity { kind: KIND, fields: fields.into_iter().map(|(n, v)| (n.to_string(), v)).collect() }
    }

    #[test]
    fn settings_and_start_state_come_from_the_physics_entity() {
        let mut n = NetPhysics::default();
        n.absorb(&physics_entity(vec![
            ("sendflags", Value::Int(1 | 2 | 4 | 256)),
            ("sv_maxspeed", Value::Float(360.0)),
            ("switches", Value::Float(32.0)),
            ("stand_view_ofs", Value::Vector([0.0, 0.0, 35.0])),
            ("crouch_view_ofs", Value::Vector([0.0, 0.0, 15.0])),
            ("physics_start_origin", Value::Vector([1.0, 2.0, 3.0])),
            ("pmove_velocity", Value::Vector([10.0, 0.0, 0.0])),
            ("physics_start_flags", Value::Float(512.0)),
            ("g_skimming_time", Value::Float(0.25)),
            ("physics_skimming_start", Value::Float(0.125)),
        ]), 0.0);
        let p = n.params.unwrap();
        assert_eq!((p.max_speed, p.walljump, p.dodging, p.gravity, p.skimming_time), (360.0, true, false, 800.0, 0.25));
        assert_eq!(n.view_heights, Some((35.0, 15.0)));
        let s = n.start.unwrap();
        assert_eq!((s.origin, s.velocity, s.on_ground, s.crouched, s.movetype, s.skimming), (Vec3::new(1.0, 2.0, 3.0), Vec3::X * 10.0, true, true, -1, 0.125));
        // Another type is not taken.
        let mut other = physics_entity(vec![("sendflags", Value::Int(4))]);
        other.kind = KIND + 1;
        n.absorb(&other, 0.0);
        assert_eq!(n.start.unwrap().origin, Vec3::new(1.0, 2.0, 3.0));
    }

    #[test]
    fn inputs_the_server_has_not_run_move_the_view_ahead() {
        let mut n = NetPhysics { params: Some(Params::default()), view_heights: Some((35.0, 15.0)), ..NetPhysics::default() };
        n.start = Some(Start { origin: Vec3::new(0.0, 0.0, 24.0), on_ground: true, teleport_time: -1.0, max_speed_mod: 1.0, movetype: -1, gravity_factor: 1.0, jump_velocity_factor: 1.0, ..Start::default() });
        // A floor at z 0, nothing else.
        let trace = |s: Vec3, e: Vec3, mins: Vec3, _maxs: Vec3| {
            let floor = -mins.z;
            let mut t = Trace { fraction: 1.0, end: e.into(), normal: [0.0; 3], start_solid: false, all_solid: false, surface_flags: 0, contents: 0 };
            if e.z < floor && s.z >= floor {
                let f = (s.z - floor) / (s.z - e.z);
                t = Trace { fraction: f, end: (s + (e - s) * f).into(), normal: [0.0, 0.0, 1.0], ..t };
            }
            t
        };
        let contents = |_: Vec3| 0;
        let env = player::Env { trace: &trace, contents: &contents };
        let walk = |sequence: u32| Some(MoveCmd { sequence, frametime: 0.0125, moves: [400.0, 0.0, 0.0], ..MoveCmd::default() });
        // Nothing to run: the start state's eyes.
        assert_eq!(n.predict(5, 5, walk, &env, 0.0), Some((Vec3::new(0.0, 0.0, 59.0), true)));
        // Ten commands forward.
        let (eye, _) = n.predict(5, 15, walk, &env, 0.0).unwrap();
        assert!(eye.x > 10.0 && eye.y.abs() < 1e-3 && (eye.z - 59.0).abs() < 1e-3, "{eye}");
        // A missing command stops the run there.
        let gap = |sequence: u32| (sequence < 8).then(|| walk(sequence).unwrap());
        assert!(n.predict(5, 15, gap, &env, 0.0).unwrap().0.x < eye.x);
        // Not before the server has run an input.
        assert_eq!(n.predict(0, 15, walk, &env, 0.0), None);
        // An observer (noclip) flies through the floor where it looks:
        // 45 degrees down.
        n.start = Some(Start { flags: FLAG_SWIM, ..n.start.unwrap() });
        let dive = |sequence: u32| Some(MoveCmd { sequence, frametime: 0.0125, angles: [45.0, 0.0, 0.0], moves: [400.0, 0.0, 0.0], ..MoveCmd::default() });
        let (eye, _) = n.predict(5, 45, dive, &env, 0.0).unwrap();
        assert!(eye.z < 0.0 && (eye.x - (59.0 - eye.z)).abs() < 1.0, "{eye}");
        // In a vehicle the server places the view: nothing predicted.
        n.vehicle = Some(30);
        assert_eq!(n.predict(5, 45, dive, &env, 0.0), None);
    }

    /// Falling in empty space: where you are depends on the steps taken.
    #[test]
    fn a_fixed_step_runs_whole_steps_and_shows_the_rest() {
        let open = |_: Vec3, e: Vec3, _: Vec3, _: Vec3| Trace { fraction: 1.0, end: e.into(), normal: [0.0; 3], start_solid: false, all_solid: false, surface_flags: 0, contents: 0 };
        let contents = |_: Vec3| 0;
        let env = player::Env { trace: &open, contents: &contents };
        let start = Start { teleport_time: -1.0, max_speed_mod: 1.0, movetype: -1, gravity_factor: 1.0, jump_velocity_factor: 1.0, ..Start::default() };
        let mut n = NetPhysics { params: Some(Params::default()), start: Some(start), fixed: true, leftover: 0.005, ..NetPhysics::default() };
        let fall = |ms: f32| move |sequence: u32| Some(MoveCmd { sequence, frametime: ms / 1000.0, ..MoveCmd::default() });
        // 5 ms left and two commands of 6: two steps of 8 ms and 1 ms.
        let (fixed, _) = n.predict(5, 7, fall(6.0), &env, 0.0).unwrap();
        // The same 17 ms, by steps of the same lengths.
        n.fixed = false;
        n.leftover = 0.001;
        let (steps, _) = n.predict(5, 7, fall(8.0), &env, 0.0).unwrap();
        assert!((fixed.z - steps.z).abs() < 1e-4, "{fixed} {steps}");
    }

    #[test]
    fn steps_are_climbed_smoothly_and_jumps_are_not() {
        let mut n = NetPhysics { params: Some(Params { step_height: 31.0, ..Params::default() }), ..NetPhysics::default() };
        let at = Vec3::new(0.0, 0.0, 100.0);
        assert_eq!(n.smooth_stairs(at, false, 200.0, 0.01).z, 100.0);
        // A step of 16 up: 2 units a frame of 10 ms; then down.
        assert_eq!(n.smooth_stairs(at + Vec3::Z * 16.0, true, 200.0, 0.01).z, 102.0);
        assert_eq!(n.smooth_stairs(at, true, 200.0, 0.01).z, 100.0);
        assert_eq!(n.smooth_stairs(at - Vec3::Z * 16.0, true, 200.0, 0.01).z, 98.0);
        // Never more than a step behind; at once in the air or when off.
        assert_eq!(n.smooth_stairs(at + Vec3::Z * 100.0, true, 200.0, 0.01).z, 169.0);
        assert_eq!(n.smooth_stairs(at, false, 200.0, 0.01).z, 100.0);
        assert_eq!(n.smooth_stairs(at + Vec3::Z * 16.0, true, 0.0, 0.01).z, 116.0);
        // After a teleport too.
        n.teleported = true;
        assert_eq!(n.smooth_stairs(at + Vec3::Z * 16.0, true, 200.0, 0.01).z, 116.0);
    }

    /// Between two updates of a lift, you are where it is.
    #[test]
    fn a_lift_carries_the_view_between_its_updates() {
        let open = |_: Vec3, e: Vec3, _: Vec3, _: Vec3| Trace { fraction: 1.0, end: e.into(), normal: [0.0; 3], start_solid: false, all_solid: false, surface_flags: 0, contents: 0 };
        let contents = |_: Vec3| 0;
        let env = player::Env { trace: &open, contents: &contents };
        let mut n = NetPhysics { params: Some(Params::default()), view_heights: Some((35.0, 15.0)), ..NetPhysics::default() };
        let update = |z: f32| {
            physics_entity(vec![
                ("sendflags", Value::Int(4 | 32768)),
                ("physics_start_origin", Value::Vector([0.0, 0.0, z + 24.0])),
                ("ground_ent", Value::Float(7.0)),
                ("physics_ground_origin", Value::Vector([0.0, 0.0, z])),
            ])
        };
        n.absorb(&update(0.0), 1.0);
        n.absorb(&update(10.0), 1.1);
        let none = |_: u32| None;
        assert!((n.predict(5, 5, none, &env, 1.05).unwrap().0.z - 64.0).abs() < 1e-3);
        assert!((n.predict(5, 5, none, &env, 1.1).unwrap().0.z - 69.0).abs() < 1e-3);
    }
}
