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
//! Not ported yet, against the QuakeC: moving grounds (`physics_ground_*`),
//! ladders, the CPMA double jump, the vehicles' own prediction and other
//! `physics_plug` hooks, the stair smoothing (`cl_stairsmoothspeed`), the
//! fixed step of `g_physics_fixed` and its leftover frame, and the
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
}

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
    /// `physics_read`: take what an update of the physics entity carries.
    pub fn absorb(&mut self, e: &Entity) {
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
            });
        }
    }

    /// `physics_view_origin`: your predicted eye position, from the
    /// server's state after input `server_sequence`, running each command
    /// from the next one to `client_sequence` that is still kept (`None`
    /// when there is nothing to predict from, as `physics_predicted`).
    pub fn predict(
        &self,
        server_sequence: u32,
        client_sequence: u32,
        command: impl Fn(u32) -> Option<MoveCmd>,
        env: &player::Env,
    ) -> Option<Vec3> {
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
            ..params
        };
        let mut p = Player::new(start.origin);
        p.velocity = start.velocity;
        p.on_ground = start.on_ground;
        p.crouched = start.crouched;
        p.teleport_time = start.teleport_time;
        p.skimming = start.skimming;
        for sequence in server_sequence + 1..=client_sequence {
            let Some(cmd) = command(sequence) else { break };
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
                p.free_frame(Vec3::from(cmd.angles), cmd.moves, cmd.frametime, &params, start.flags & FLAG_SWIM != 0, env.trace);
            } else {
                p.frame(&input, cmd.frametime, &params, env);
            }
        }
        Some(match self.view_heights {
            Some((stand, crouch)) => p.origin + Vec3::Z * if p.crouched { crouch } else { stand },
            None => p.eye(),
        })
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
        ]));
        let p = n.params.unwrap();
        assert_eq!((p.max_speed, p.walljump, p.dodging, p.gravity, p.skimming_time), (360.0, true, false, 800.0, 0.25));
        assert_eq!(n.view_heights, Some((35.0, 15.0)));
        let s = n.start.unwrap();
        assert_eq!((s.origin, s.velocity, s.on_ground, s.crouched, s.movetype, s.skimming), (Vec3::new(1.0, 2.0, 3.0), Vec3::X * 10.0, true, true, -1, 0.125));
        // Another type is not taken.
        let mut other = physics_entity(vec![("sendflags", Value::Int(4))]);
        other.kind = KIND + 1;
        n.absorb(&other);
        assert_eq!(n.start.unwrap().origin, Vec3::new(1.0, 2.0, 3.0));
    }

    #[test]
    fn inputs_the_server_has_not_run_move_the_view_ahead() {
        let mut n = NetPhysics { params: Some(Params::default()), view_heights: Some((35.0, 15.0)), ..NetPhysics::default() };
        n.start = Some(Start { origin: Vec3::new(0.0, 0.0, 24.0), on_ground: true, teleport_time: -1.0, max_speed_mod: 1.0, movetype: -1, gravity_factor: 1.0, ..Start::default() });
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
        assert_eq!(n.predict(5, 5, walk, &env), Some(Vec3::new(0.0, 0.0, 59.0)));
        // Ten commands forward.
        let eye = n.predict(5, 15, walk, &env).unwrap();
        assert!(eye.x > 10.0 && eye.y.abs() < 1e-3 && (eye.z - 59.0).abs() < 1e-3, "{eye}");
        // A missing command stops the run there.
        let gap = |sequence: u32| (sequence < 8).then(|| walk(sequence).unwrap());
        assert!(n.predict(5, 15, gap, &env).unwrap().x < eye.x);
        // Not before the server has run an input.
        assert_eq!(n.predict(0, 15, walk, &env), None);
        // An observer (noclip) flies through the floor where it looks:
        // 45 degrees down.
        n.start = Some(Start { flags: FLAG_SWIM, ..n.start.unwrap() });
        let dive = |sequence: u32| Some(MoveCmd { sequence, frametime: 0.0125, angles: [45.0, 0.0, 0.0], moves: [400.0, 0.0, 0.0], ..MoveCmd::default() });
        let eye = n.predict(5, 45, dive, &env).unwrap();
        assert!(eye.z < 0.0 && (eye.x - (59.0 - eye.z)).abs() < 1.0, "{eye}");
        // In a vehicle the server places the view: nothing predicted.
        n.vehicle = Some(30);
        assert_eq!(n.predict(5, 45, dive, &env), None);
    }
}
