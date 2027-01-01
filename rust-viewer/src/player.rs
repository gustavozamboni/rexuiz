//! Walking player, ported from Rexuiz's QuakeC `physics_player_frame` and
//! `physics_move` (`1vs1/qcsrc/client-server/physics.qc`).
//!
//! Only the default rules are kept: ground friction and acceleration,
//! QuakeWorld-style air acceleration, jumping (with `g_pogostick 1`, the
//! jump key can stay down), crouching, stepping up stairs, sliding along
//! walls, swimming and jumping out of water. The double jump, wall jump
//! and dodging (`physics_player_jump`, `physics_player_touch_wall`,
//! `physics_dodging`) are ported but off, as in the game (`g_doublejump
//! 0`, `g_walljump 0`, `g_dodging 0`); [`Params`] turns each on alone.
//! Skimming (`g_skimming_time`, Quake 3's corner skimming, off but in
//! Defrag and the Q3 physics) keeps the speed of a landing for a moment.
//! Not ported yet: `g_q2doublejump`, `g_cpmdoublejump`, CPMA air
//! control and moving platforms. Everything here takes an [`Env`] so it
//! can be tested without a map.

use glam::Vec3;
use rexuiz_assets::collision::{CONTENTS_LIQUID, SURF_NOIMPACT, Trace};

/// Movement settings, defaults from `1vs1/cfg/physics.in` (the `g_*` cvars
/// copied into `sv_*`).
#[derive(Debug, Clone, Copy)]
pub struct Params {
    pub max_speed: f32,
    pub max_air_speed: f32,
    pub accelerate: f32,
    pub air_accelerate: f32,
    /// Share of QuakeWorld-style air acceleration, 0 to 1.
    pub air_accel_qw: f32,
    pub air_accel_sideways_friction: f32,
    pub friction: f32,
    /// Below this ground speed, friction acts as if the speed were this.
    pub stop_speed: f32,
    pub gravity: f32,
    pub jump_velocity: f32,
    pub step_height: f32,
    /// Speed lost per step climbed in the air, as a share.
    pub step_air_slowdown: f32,
    pub max_water_speed: f32,
    pub water_friction: f32,
    /// `g_waterfriction_use_waterlevel` (Rexuiz 2026-12, on in Defrag):
    /// the water friction scales with the water level less one, so a
    /// swimmer (level 2) keeps the plain friction and one fully under
    /// (level 3) gets twice as much.
    pub water_friction_use_waterlevel: bool,
    pub water_accelerate: f32,
    /// Upward speed of a jump out of water onto a ledge.
    pub water_jump_velocity: f32,
    /// The grappling hook's rope (`g_balance_grapplehook_*`, with
    /// `g_grappling_hook_tarzan 2`): reeled in at `hook_speed_pull` down
    /// to `hook_length_min`, pulling with `hook_force_rubber` (plus
    /// `_overstretch` while moving away) at full strength once
    /// `hook_stretch` longer than the rope, and slowing the player by
    /// `hook_air_friction` a second.
    pub hook_speed_pull: f32,
    pub hook_length_min: f32,
    pub hook_stretch: f32,
    pub hook_force_rubber: f32,
    pub hook_force_rubber_overstretch: f32,
    pub hook_air_friction: f32,
    /// `g_doublejump` (off by default): once in the air, with the jump
    /// key pressed again and rising slower than half a jump, the upward
    /// speed becomes `doublejump_speed` (`g_doublejump_speed 400`).
    pub doublejump: bool,
    /// `sv_pogostick`: a held jump key jumps again at each landing;
    /// otherwise it must be released first.
    pub pogostick: bool,
    pub doublejump_speed: f32,
    /// `g_walljump` (off by default) and its `g_walljump_*` settings: in
    /// the air, jumping next to a wall pushes off it, at most every
    /// `walljump_delay` seconds and from another wall after
    /// `walljump_delay - walljump_delay_other_plane`.
    pub walljump: bool,
    pub walljump_delay: f32,
    pub walljump_delay_other_plane: f32,
    pub walljump_force: f32,
    pub walljump_velocity_xy_factor: f32,
    pub walljump_velocity_z_factor: f32,
    pub walljump_smokeparticle_num: f32,
    pub walljump_velocity_reflection: f32,
    pub walljump_other_plane_cos: f32,
    /// `g_dodging` (off by default): tapping a movement key twice within
    /// 0.2 s on the ground throws you that way at `dodging_horiz_speed`
    /// and up by `dodging_up_speed`, at most every `dodging_delay`
    /// seconds, with the jump sound when `dodging_sound`.
    pub dodging: bool,
    pub dodging_delay: f32,
    pub dodging_up_speed: f32,
    pub dodging_horiz_speed: f32,
    pub dodging_sound: bool,
    /// `g_skimming_time` (0, off): landing faster than an eighth of a
    /// jump's speed, the player keeps the speed of the fall along the
    /// floor for this many seconds, so a wall or a step corner met
    /// meanwhile does not slow them down.
    pub skimming_time: f32,
}

impl Default for Params {
    fn default() -> Self {
        Self {
            max_speed: 400.0,
            max_air_speed: 220.0,
            accelerate: 8.0,
            air_accelerate: 5.5,
            air_accel_qw: 0.95,
            air_accel_sideways_friction: 0.35,
            friction: 7.0,
            stop_speed: 100.0,
            gravity: 800.0,
            jump_velocity: 300.0,
            step_height: 34.0,
            step_air_slowdown: 0.05,
            max_water_speed: 280.0,
            water_friction: 7.0,
            water_friction_use_waterlevel: false,
            water_accelerate: 8.0,
            water_jump_velocity: 225.0,
            hook_speed_pull: 2000.0,
            hook_length_min: 50.0,
            hook_stretch: 50.0,
            hook_force_rubber: 2000.0,
            hook_force_rubber_overstretch: 1000.0,
            hook_air_friction: 0.2,
            doublejump: false,
            pogostick: true,
            doublejump_speed: 400.0,
            walljump: false,
            walljump_delay: 1.0,
            walljump_delay_other_plane: 0.5,
            walljump_force: 133.7,
            walljump_velocity_xy_factor: 1.15,
            walljump_velocity_z_factor: 1.5,
            walljump_smokeparticle_num: 10.0,
            walljump_velocity_reflection: 1.0,
            walljump_other_plane_cos: 0.0,
            dodging: false,
            dodging_delay: 0.5,
            dodging_up_speed: 200.0,
            dodging_horiz_speed: 600.0,
            dodging_sound: true,
            skimming_time: 0.0,
        }
    }
}

/// Player box and eye heights from the `g_player_*` cvars.
pub const STAND_MINS: Vec3 = Vec3::new(-16.0, -16.0, -24.0);
pub const STAND_MAXS: Vec3 = Vec3::new(16.0, 16.0, 45.0);
pub const CROUCH_MAXS: Vec3 = Vec3::new(16.0, 16.0, 25.0);
pub const STAND_VIEW_HEIGHT: f32 = 35.0;
const CROUCH_VIEW_HEIGHT: f32 = 15.0;

/// What the player asks for this frame, in DarkPlacesRM's units: movement
/// speeds come from `cl_forwardspeed 400`, `cl_backspeed 400` and
/// `cl_sidespeed 350`.
#[derive(Debug, Clone, Copy, Default)]
pub struct Input {
    /// Forward speed, negative to go back.
    pub forward: f32,
    /// Speed to the right, negative to go left.
    pub side: f32,
    /// View yaw in radians, 0 along +X.
    pub yaw: f32,
    /// View pitch in radians, up positive; only swimming uses it.
    pub pitch: f32,
    pub jump: bool,
    pub crouch: bool,
    /// Touching a `func_ladder` (its `ladder_time` not yet over).
    pub ladder: bool,
    /// Where a latched grappling hook pulls from (`hook_get`).
    pub hook: Option<Vec3>,
}

pub type TraceFn<'a> = dyn Fn(Vec3, Vec3, Vec3, Vec3) -> Trace + 'a;

/// What the player moves through.
pub struct Env<'a> {
    /// Box trace against everything that blocks players:
    /// `(start, end, mins, maxs)`.
    pub trace: &'a TraceFn<'a>,
    /// Contents bits at a point, for liquids.
    pub contents: &'a dyn Fn(Vec3) -> i32,
}

/// How deep the player is in a liquid (`VM_WATERLEVEL_*`).
pub const WATER_NONE: u8 = 0;
pub const WATER_FEET: u8 = 1;
pub const WATER_SWIMMING: u8 = 2;
pub const WATER_SUBMERGED: u8 = 3;

#[derive(Debug, Clone, Copy)]
pub struct Player {
    pub origin: Vec3,
    pub velocity: Vec3,
    pub on_ground: bool,
    pub crouched: bool,
    /// One of the `WATER_*` levels.
    pub water_level: u8,
    /// Liquid contents bits at the feet (`watertype`), 0 out of liquids.
    pub water_type: i32,
    /// Seconds left without control after a teleport or during a jump out
    /// of water (`physics_teleport_time`); negative when unused.
    pub teleport_time: f32,
    /// Horizontal push of a jump out of water, or `None`.
    water_jump: Option<Vec3>,
    /// The hook's rope length (`hook_length`); negative until measured.
    pub rope_length: f32,
    /// The speed the rope gave the player this frame along it, which it
    /// takes from a hooked player (`hook_pull_aiment`'s `dv`).
    pub rope_pull: Vec3,
    /// This frame jumped off the ground (`physics_on_jump_hook`), for the
    /// sounds.
    pub jumped: bool,
    /// This frame made a wall jump, a double jump or a dodge, which play
    /// the jump sound whatever `g_jump_grunt` says.
    pub jump_voice: bool,
    /// `smoke_ring` effects of this frame's wall or double jump: where,
    /// along what and how many; a frame makes at most one of each.
    pub smoke: [Option<(Vec3, Vec3, f32)>; 2],
    /// `FLAG_JUMPRELEASED`: the jump key was up since the last jump.
    pub jump_released: bool,
    /// `FLAG_DOUBLEJUMP`: the double jump (or a dodge) is spent until the
    /// ground.
    double_jumped: bool,
    /// `lastwj`, `lastwjplane`: seconds until the next wall jump, and the
    /// last wall's normal.
    pub last_wj: f32,
    last_wj_plane: Vec3,
    /// `physics_dodging`'s key memory: which of forward, back, right and
    /// left were down (`lastkeys`), the seconds left to tap each again
    /// (`last_*_KEY_time`) and until the next dodge (`last_dodging_time`).
    dodge_keys: [bool; 4],
    dodge_taps: [f32; 4],
    dodge_wait: f32,
    /// `physics_skimming`: seconds of skimming left, 0 when not.
    pub skimming: f32,
}

impl Player {
    pub fn new(origin: Vec3) -> Self {
        Self {
            origin,
            velocity: Vec3::ZERO,
            on_ground: false,
            crouched: false,
            water_level: WATER_NONE,
            water_type: 0,
            teleport_time: 0.0,
            water_jump: None,
            rope_length: -1.0,
            rope_pull: Vec3::ZERO,
            jumped: false,
            jump_voice: false,
            smoke: [None; 2],
            jump_released: true,
            double_jumped: false,
            last_wj: 0.0,
            last_wj_plane: Vec3::ZERO,
            dodge_keys: [false; 4],
            dodge_taps: [0.0; 4],
            dodge_wait: 0.0,
            skimming: 0.0,
        }
    }

    /// `SV_Physics_Toss` for `MOVETYPE_TOSS`, the movement of a detached
    /// corpse with the box `mins`, `maxs`: on the ground it stays put
    /// unless pushed up by at least 1/32 unit/s; otherwise gravity pulls
    /// and it moves, sliding along walls (`ClipVelocity` with overbounce 1,
    /// the rest of the move going on as with
    /// `sv_gameplayfix_slidemoveprojectiles 1`, up to 5 times) and stopping
    /// dead on a floor (normal Z above 0.7).
    pub fn toss(&mut self, dt: f32, gravity: f32, mins: Vec3, maxs: Vec3, env: &Env) {
        if self.on_ground {
            if self.velocity.z < 1.0 / 32.0 {
                return;
            }
            self.on_ground = false;
        }
        self.velocity.z -= gravity * dt;
        let mut left = dt;
        for _ in 0..5 {
            if left <= 0.0 {
                break;
            }
            let t = (env.trace)(self.origin, self.origin + self.velocity * left, mins, maxs);
            self.origin = Vec3::from(t.end);
            if t.fraction >= 1.0 {
                break;
            }
            left *= 1.0 - t.fraction.min(1.0);
            let normal = Vec3::from(t.normal);
            self.velocity -= normal * self.velocity.dot(normal);
            if normal.z > 0.7 {
                self.on_ground = true;
                self.velocity = Vec3::ZERO;
                break;
            }
        }
    }

    pub fn maxs(&self) -> Vec3 {
        if self.crouched { CROUCH_MAXS } else { STAND_MAXS }
    }

    /// Eye position.
    pub fn eye(&self) -> Vec3 {
        self.origin + Vec3::Z * self.view_height()
    }

    fn view_height(&self) -> f32 {
        if self.crouched { CROUCH_VIEW_HEIGHT } else { STAND_VIEW_HEIGHT }
    }

    fn trace(&self, trace: &TraceFn, from: Vec3, to: Vec3) -> Trace {
        trace(from, to, STAND_MINS, self.maxs())
    }

    /// Whether the player's box fits where it is.
    pub fn fits(&self, trace: &TraceFn) -> bool {
        !self.trace(trace, self.origin, self.origin).start_solid
    }

    /// Advance by `dt` seconds (`physics_player_frame`).
    pub fn frame(&mut self, input: &Input, dt: f32, p: &Params, env: &Env) {
        let trace = env.trace;
        self.teleport_time -= dt;
        self.jump_voice = false;
        self.smoke = [None; 2];
        if self.last_wj > 0.0 {
            self.last_wj -= dt;
        }
        if p.dodging {
            for t in self.dodge_taps.iter_mut().filter(|t| **t > 0.0) {
                *t -= dt;
            }
        }
        if self.dodge_wait > 0.0 {
            self.dodge_wait -= dt;
        }
        self.update_water(env);
        // `physics_lastflags`: on the ground at the end of the last frame.
        let was_on_ground = self.on_ground;
        self.update_ground(trace, was_on_ground, p);
        if self.on_ground {
            self.double_jumped = false;
        }
        if input.crouch {
            self.crouched = true;
        } else if self.crouched {
            // Stand up only if the standing box fits.
            let up = Vec3::Z * (STAND_MAXS.z - STAND_MINS.z);
            let t = trace(self.origin, self.origin + up, STAND_MINS, STAND_MAXS - up);
            if !t.start_solid && t.fraction == 1.0 {
                self.crouched = false;
            }
        }
        self.jumped = false;
        if input.jump {
            self.player_jump(input, p, trace);
        } else {
            self.jump_released = true;
            self.dodge(input, p);
        }
        if self.water_level == WATER_SWIMMING {
            self.check_water_jump(input.yaw, p, trace);
        }
        // `physics_player_plug`: the hook changes the speed, then the
        // movement goes on as usual.
        self.rope_pull = Vec3::ZERO;
        match input.hook {
            Some(anchor) => self.pull_rope(anchor, input.crouch, dt, p),
            None => self.rope_length = -1.0,
        }

        let forward = Vec3::new(input.yaw.cos(), input.yaw.sin(), 0.0);
        let right = Vec3::new(input.yaw.sin(), -input.yaw.cos(), 0.0);
        let wishvel = forward * input.forward + right * input.side;
        let wishdir = wishvel.normalize_or_zero();
        let mut gravity = p.gravity;
        if let Some(push) = self.water_jump {
            self.velocity.x = push.x;
            self.velocity.y = push.y;
            if self.teleport_time < 0.0 || self.water_level == WATER_NONE || self.velocity.z < 0.0 {
                self.water_jump = None;
                self.teleport_time = 0.0;
            }
        } else if self.on_ground {
            let speed = self.velocity.truncate().length();
            if speed > 0.0 {
                let f = if speed < p.stop_speed {
                    1.0 - dt * (p.stop_speed / speed) * p.friction
                } else {
                    1.0 - dt * p.friction
                };
                if f > 0.0 {
                    self.velocity *= f;
                } else {
                    self.velocity.x = 0.0;
                    self.velocity.y = 0.0;
                }
            }
            let mut wishspeed = wishvel.length().min(p.max_speed);
            if self.crouched {
                wishspeed *= 0.5;
            }
            if self.teleport_time <= 0.0 {
                self.accelerate(wishdir, wishspeed, wishspeed, p.accelerate, 1.0, 0.0, dt);
            }
        } else if self.water_level >= WATER_SWIMMING {
            // Swimming follows the view pitch; the jump key swims up and
            // with no key the player sinks slowly.
            gravity = 0.0;
            let (sp, cp) = input.pitch.sin_cos();
            let look = Vec3::new(input.yaw.cos() * cp, input.yaw.sin() * cp, sp);
            let up = if input.jump { p.max_speed } else { 0.0 };
            let mut wishvel = look * input.forward + right * input.side + Vec3::Z * up;
            if wishvel == Vec3::ZERO {
                wishvel.z = -p.gravity * 0.075;
            }
            let wishspeed = wishvel.length().min(p.max_water_speed);
            let level = if p.water_friction_use_waterlevel { self.water_level as f32 - 1.0 } else { 1.0 };
            self.velocity *= (1.0 - dt * p.water_friction * level).max(0.0);
            self.accelerate(wishvel.normalize_or_zero(), wishspeed, wishspeed, p.water_accelerate, 1.0, 0.0, dt);
        } else if input.ladder {
            // On a ladder (after the ground and water cases, as in
            // QuakeC): no gravity, ground friction, and the view pitch
            // climbs; the jump key adds the jump speed upwards.
            self.on_ground = false;
            gravity = 0.0;
            let (sp, cp) = input.pitch.sin_cos();
            let look = Vec3::new(input.yaw.cos() * cp, input.yaw.sin() * cp, sp);
            let mut wishvel = look * input.forward + right * input.side;
            if input.jump {
                wishvel.z += p.jump_velocity;
            }
            self.velocity *= (1.0 - dt * p.friction).max(0.0);
            let wishspeed = wishvel.length().min(p.max_speed);
            if self.teleport_time <= 0.0 {
                self.accelerate(wishvel.normalize_or_zero(), wishspeed, wishspeed, p.accelerate, 1.0, 0.0, dt);
            }
        } else {
            let wishspeed0 = wishvel.length().min(p.max_speed);
            let mut wishspeed = wishvel.length().min(p.max_air_speed);
            if self.crouched {
                wishspeed *= 0.5;
            }
            if self.teleport_time <= 0.0 {
                let sideways = p.air_accel_sideways_friction / p.max_air_speed;
                self.accelerate(wishdir, wishspeed, wishspeed0, p.air_accelerate, p.air_accel_qw, sideways, dt);
            }
        }
        self.slide_move(dt, gravity, p, trace, was_on_ground);
    }

    /// `physics_player_jump` with `g_pogostick 1`: a wall jump or a double
    /// jump in the air when enabled, else a jump off the ground.
    fn player_jump(&mut self, input: &Input, p: &Params, trace: &TraceFn) {
        if self.water_level >= WATER_SWIMMING {
            return;
        }
        let wait = if p.walljump_delay_other_plane != 0.0 { p.walljump_delay - p.walljump_delay_other_plane } else { 0.0 };
        if p.walljump
            && !self.on_ground
            && self.last_wj <= wait
            && let Some((normal, at)) = self.touch_wall(p, trace)
            && (self.last_wj <= 0.0 || self.last_wj_plane.dot(normal) <= p.walljump_other_plane_cos)
        {
            self.last_wj = p.walljump_delay;
            self.last_wj_plane = normal;
            self.velocity -= normal * self.velocity.dot(normal) * p.walljump_velocity_reflection;
            self.velocity.x = (self.velocity.x + normal.x * p.walljump_force) / p.walljump_velocity_xy_factor;
            self.velocity.y = (self.velocity.y + normal.y * p.walljump_force) / p.walljump_velocity_xy_factor;
            self.velocity.z = p.jump_velocity * p.walljump_velocity_z_factor;
            // "thanks Synap for the idea": crouching jumps down the wall.
            if input.crouch {
                self.velocity.z = -self.velocity.z;
            }
            self.smoke[0] = Some((at, normal, p.walljump_smokeparticle_num));
            self.jump_voice = true;
        }
        if p.doublejump && !self.double_jumped && self.jump_released && !self.on_ground && self.velocity.z < p.jump_velocity * 0.5 {
            self.double_jumped = true;
            self.velocity.z = p.doublejump_speed;
            self.smoke[1] = Some((self.origin, Vec3::Z, 10.0));
            self.jump_voice = true;
        }
        if !self.on_ground || !(p.pogostick || self.jump_released) {
            return;
        }
        self.velocity.z += p.jump_velocity;
        self.on_ground = false;
        self.jump_released = false;
        self.jumped = true;
    }

    /// `physics_player_touch_wall`: a wall (normal z under 0.2, not sky)
    /// within 10 units along the horizontal speed, then along +X, -X, +Y
    /// and -Y, for a box raised by the step height; a wall like the last
    /// one jumped from counts only once `lastwj` is over. Returns its
    /// normal and where the box stopped.
    fn touch_wall(&self, p: &Params, trace: &TraceFn) -> Option<(Vec3, Vec3)> {
        let mins = STAND_MINS + Vec3::Z * p.step_height;
        let maxs = self.maxs();
        let flat = Vec3::new(self.velocity.x, self.velocity.y, 0.0);
        let along = (flat != Vec3::ZERO).then(|| flat.normalize());
        along.into_iter().chain([Vec3::X, Vec3::NEG_X, Vec3::Y, Vec3::NEG_Y]).find_map(|dir| {
            let t = trace(self.origin, self.origin + dir * 10.0, mins, maxs);
            let normal = Vec3::from(t.normal);
            let ok = t.fraction < 1.0
                && normal.z < 0.2
                && t.surface_flags & SURF_NOIMPACT == 0
                && (self.last_wj <= 0.0 || self.last_wj_plane.dot(normal) <= p.walljump_other_plane_cos);
            ok.then(|| (normal, Vec3::from(t.end)))
        })
    }

    /// `physics_dodging`, while the jump key is up: on the ground, a key
    /// pressed again within 0.2 s of its last press throws you along it.
    /// As in QuakeC, a forward tap counts only when it is the double one,
    /// while back, right and left set their direction on any press.
    fn dodge(&mut self, input: &Input, p: &Params) {
        const TIMEOUT: f32 = 0.2;
        if !p.dodging || self.dodge_wait > 0.0 || !self.on_ground {
            return;
        }
        let mut tap = Vec3::ZERO;
        let mut detected = false;
        // Forward, back, right, left: the key down, its direction and the
        // opposite key.
        let keys = [(input.forward > 0.0, 0, 1), (input.forward < 0.0, 1, 0), (input.side > 0.0, 2, 3), (input.side < 0.0, 3, 2)];
        for (down, k, opposite) in keys {
            if !down {
                self.dodge_keys[k] = false;
                continue;
            }
            if !self.dodge_keys[k] {
                let value = if k % 2 == 0 { 1.0 } else { -1.0 };
                let tapped = self.dodge_taps[k] > 0.0;
                if k == 0 {
                    if tapped {
                        tap.x = value;
                        detected = true;
                    }
                } else {
                    if k == 1 {
                        tap.x = value;
                    } else {
                        tap.y = value;
                    }
                    detected |= tapped;
                }
                self.dodge_taps[k] = TIMEOUT;
            }
            self.dodge_keys[k] = true;
            self.dodge_keys[opposite] = false;
        }
        if !detected || self.water_level >= WATER_SWIMMING {
            return;
        }
        // `makevectors(self.angles)`: the body's pitch is a third of the
        // view's, read with the model pitch sign, so looking up tilts the
        // throw down a little.
        let pitch = input.pitch / 3.0;
        let (sy, cy) = input.yaw.sin_cos();
        let (sp, cp) = pitch.sin_cos();
        let forward = Vec3::new(cp * cy, cp * sy, -sp);
        let right = Vec3::new(sy, -cy, 0.0);
        let up = Vec3::new(sp * cy, sp * sy, cp);
        self.on_ground = false;
        self.double_jumped = true;
        if tap.x != 0.0 && tap.y != 0.0 {
            tap *= 0.5f32.sqrt();
        }
        let v = forward * p.dodging_horiz_speed * tap.x + right * p.dodging_horiz_speed * tap.y + up * p.dodging_up_speed;
        self.velocity.x = v.x;
        self.velocity.y = v.y;
        self.velocity.z += v.z;
        self.jump_voice = p.dodging_sound;
        self.dodge_wait = p.dodging_delay;
    }

    /// `physics_hook` with `g_grappling_hook_tarzan 2`: reel the rope in
    /// (not while crouching), then pull the player towards `anchor` by how
    /// much longer than the rope they are.
    fn pull_rope(&mut self, anchor: Vec3, crouch: bool, dt: f32, p: &Params) {
        let dist = (anchor - self.origin).length();
        let dir = (anchor - self.origin).normalize_or_zero();
        if self.rope_length < 0.0 {
            self.rope_length = dist;
        }
        let v0 = self.velocity;
        let length = if crouch { self.rope_length } else { (self.rope_length - p.hook_speed_pull * dt).max(p.hook_length_min) };
        let strength = ((dist - length) / p.hook_stretch).clamp(0.0, 1.0);
        self.rope_length = length;
        let mut v = v0 * (1.0 - dt * p.hook_air_friction);
        if v.dot(dir) < 0.0 {
            v += dir * (dt * strength * p.hook_force_rubber_overstretch);
        }
        v += dir * (dt * strength * p.hook_force_rubber);
        self.rope_pull = dir * (v - v0).dot(dir);
        self.velocity = v;
    }

    /// The liquid part of `physics_update_status`: feet, waist and eyes.
    fn update_water(&mut self, env: &Env) {
        let liquid = |z: f32| (env.contents)(Vec3::new(self.origin.x, self.origin.y, self.origin.z + z)) & CONTENTS_LIQUID;
        let wet = |z: f32| liquid(z) != 0;
        self.water_type = liquid(STAND_MINS.z + 1.0);
        let maxs = self.maxs();
        self.water_level = if !wet(STAND_MINS.z + 1.0) {
            WATER_NONE
        } else if !wet((STAND_MINS.z + maxs.z) * 0.5) {
            WATER_FEET
        } else if !wet(self.view_height()) {
            WATER_SWIMMING
        } else {
            WATER_SUBMERGED
        };
    }

    /// `physics_check_water_jump`: a wall at the waist with open space at
    /// head height lifts the player out of the water for up to 2 seconds.
    fn check_water_jump(&mut self, yaw: f32, p: &Params, trace: &TraceFn) {
        let forward = Vec3::new(yaw.cos(), yaw.sin(), 0.0);
        let mut start = self.origin + Vec3::Z * ((STAND_MINS.z + self.maxs().z) * 0.5);
        let t = trace(start, start + forward * 24.0, Vec3::splat(-1.0), Vec3::splat(1.0));
        if t.fraction < 1.0 {
            start.z = self.origin.z + self.maxs().z;
            let push = Vec3::from(t.normal) * -50.0;
            if trace(start, start + forward * 24.0, Vec3::ZERO, Vec3::ZERO).fraction == 1.0 {
                self.water_jump = Some(push);
                self.velocity.z = p.water_jump_velocity;
                self.teleport_time = 2.0;
            }
        }
    }

    /// Place the player after a teleport: no ground, movement locked for
    /// `lock` seconds (`g_teleport_time`).
    pub fn teleport(&mut self, origin: Vec3, velocity: Vec3, lock: f32) {
        self.origin = origin;
        self.velocity = velocity;
        self.on_ground = false;
        self.teleport_time = lock;
    }

    /// The ground part of `physics_update_status`: standing needs a floor
    /// within 1/8 unit, steep at most about 45 degrees, not moving away.
    fn update_ground(&mut self, trace: &TraceFn, was_on_ground: bool, p: &Params) {
        let down = Vec3::new(0.0, 0.0, 0.125);
        let mut t = self.trace(trace, self.origin, self.origin - down);
        if t.start_solid {
            self.unstuck(trace);
            t = self.trace(trace, self.origin, self.origin - down);
        }
        let normal = Vec3::from(t.normal);
        let into_ground = self.velocity.dot(normal);
        self.on_ground =
            self.water_level < WATER_SWIMMING && t.fraction <= 0.01 && normal.z > 0.7 && into_ground <= 0.0;
        if self.on_ground {
            // Landing fast starts skimming (before the fall is taken off).
            if p.skimming_time != 0.0 && !was_on_ground && self.velocity.z < -0.125 * p.jump_velocity {
                self.skimming = p.skimming_time;
            }
            if into_ground < 0.0 {
                self.velocity -= into_ground * normal;
            }
        } else if self.water_level < WATER_SWIMMING && self.skimming > 0.0 && t.fraction <= 0.01 {
            // Skimming along a slope too steep to stand on.
            self.velocity -= normal * self.velocity.dot(normal);
        }
    }

    /// `physics_unstuck`: try a box height up or down, then a box width
    /// along each horizontal axis, then crouching.
    fn unstuck(&mut self, trace: &TraceFn) {
        let size = self.maxs() - STAND_MINS;
        for offset in [Vec3::Z * size.z, -Vec3::Z * size.z, Vec3::Y * size.y, -Vec3::Y * size.y, Vec3::X * size.x, -Vec3::X * size.x]
        {
            let t = self.trace(trace, self.origin + offset, self.origin);
            let end = Vec3::from(t.end);
            if !self.trace(trace, end, end).start_solid {
                self.origin = end;
                return;
            }
        }
        if !self.crouched && !trace(self.origin, self.origin, STAND_MINS, CROUCH_MAXS).start_solid {
            self.crouched = true;
        }
    }

    /// The cheat movements of `physics_player_frame`, which Rexuiz also
    /// gives observers: noclip (`FLAG_SWIM`), straight through walls, or
    /// fly (`FLAG_FLY`), sliding along them without gravity. Both slow by
    /// `friction`, then speed up along the view (`angles` in degrees,
    /// pitch down positive) by the forward, side and up `moves`, up to
    /// `max_speed`.
    pub fn free_frame(&mut self, angles: Vec3, moves: [f32; 3], dt: f32, p: &Params, noclip: bool, trace: &TraceFn) {
        self.teleport_time -= dt;
        self.velocity *= 1.0 - dt * p.friction;
        let (forward, right, _) = crate::portals::angle_vectors(angles);
        let wishvel = forward * moves[0] + right * moves[1] + Vec3::Z * moves[2];
        let wishdir = wishvel.normalize_or_zero();
        let wishspeed = wishvel.length().min(p.max_speed);
        if self.teleport_time <= 0.0 {
            self.accelerate(wishdir, wishspeed, wishspeed, p.accelerate, 1.0, 0.0, dt);
        }
        if noclip {
            self.origin += self.velocity * dt;
        } else {
            self.slide_move(dt, 0.0, p, trace, true);
        }
    }

    /// `physics_accelerate`: `accel_qw` 1 is QuakeWorld acceleration toward
    /// `wishspeed`, lower values blend in a constant push; `side_friction`
    /// slows the speed across `wishdir`.
    #[allow(clippy::too_many_arguments)]
    fn accelerate(&mut self, wishdir: Vec3, wishspeed: f32, wishspeed0: f32, accel: f32, accel_qw: f32, side_friction: f32, dt: f32) {
        let save_speed = self.velocity.length_squared();
        let mut straight = self.velocity.dot(wishdir);
        let vz = self.velocity.z;
        let mut perpendicular = self.velocity - straight * wishdir - vz * Vec3::Z;
        let add = wishspeed - straight;
        if add > 0.0 {
            straight += add.min(accel * dt * wishspeed0) * accel_qw;
        }
        if wishspeed > 0.0 {
            straight += wishspeed.min(accel * dt * wishspeed0) * (1.0 - accel_qw);
        }
        let side = perpendicular.length_squared();
        if side_friction < 0.0 && side > 0.0 {
            let f = 1.0 + dt * wishspeed * side_friction;
            let fmin = (save_speed - straight * straight) / side;
            perpendicular *= if fmin <= 0.0 { f } else { fmin.max(f).min(1.0) };
        } else {
            perpendicular *= 1.0 - dt * wishspeed * side_friction;
        }
        self.velocity = straight * wishdir + vz * Vec3::Z + perpendicular;
    }

    /// `physics_move`: gravity in two halves around up to 8 slides, with a
    /// step up over vertical walls lower than `step_height`.
    fn slide_move(&mut self, dt: f32, gravity: f32, p: &Params, trace: &TraceFn, was_on_ground: bool) {
        let half_gravity = gravity * dt * 0.5;
        self.velocity.z -= half_gravity;
        // `physics_skimming_velocity`: what the move ends with while
        // skimming, whatever it hit.
        let mut skimming_velocity = self.velocity;
        let mut time = dt;
        let mut blocked = 0;
        let mut previous_normal = Vec3::ZERO;
        let mins = STAND_MINS;
        for _ in 0..8 {
            if self.velocity == Vec3::ZERO {
                break;
            }
            let target = self.origin + time * self.velocity;
            let t = self.trace(trace, self.origin, target);
            let (mut end, mut fraction, mut normal) = (Vec3::from(t.end), t.fraction, Vec3::from(t.normal));
            if fraction < 1.0 {
                // Hitting a floor in the air, falling fast: skim, with the
                // speed along that floor, for the rest of this frame too.
                if p.skimming_time != 0.0 && !was_on_ground && normal.z > 0.7 && self.velocity.z < -0.125 * p.jump_velocity {
                    if self.skimming == 0.0 {
                        skimming_velocity = self.velocity - normal.dot(self.velocity) * normal;
                    }
                    self.skimming = p.skimming_time + time * (1.0 - fraction);
                }
                // On stairs, a slightly higher box tells a step's vertical
                // side from the slope of its edge.
                if normal.z > 0.0 && normal.z < 1.0 && self.on_ground {
                    let t2 = trace(self.origin, target, mins + Vec3::Z * 0.03125, self.maxs());
                    if t2.normal[2] == 0.0 && end.distance(Vec3::from(t2.end)) < 0.03125 {
                        (end, fraction, normal) = (Vec3::from(t2.end), t2.fraction, Vec3::from(t2.normal));
                    }
                }
                if normal.z.abs() < 0.01 {
                    // A wall: try the rest of the move one step higher, then
                    // come back down.
                    time -= time * fraction;
                    fraction = 0.0;
                    let raised = end + Vec3::Z * p.step_height;
                    let mut ahead = end + time * self.velocity;
                    ahead.z = raised.z;
                    let up = self.trace(trace, raised, ahead);
                    if !up.start_solid && up.fraction > 0.0 {
                        let top = Vec3::from(up.end);
                        let down = self.trace(trace, top, Vec3::new(top.x, top.y, end.z));
                        let floor = Vec3::from(down.normal);
                        if floor.z > 0.7 || floor == Vec3::ZERO || self.on_ground {
                            (fraction, normal, end) = (up.fraction, Vec3::from(up.normal), Vec3::from(down.end));
                            if !self.on_ground {
                                self.velocity *= 1.0 - down.fraction * p.step_air_slowdown;
                            }
                        }
                    }
                }
            }
            if end == self.origin {
                // Stuck in a corner: slide along the crease of two planes,
                // or push off the same plane a little.
                if blocked > 0 {
                    if previous_normal.dot(normal) < 0.0 {
                        let crease = previous_normal.cross(normal).normalize_or_zero();
                        self.velocity = crease * self.velocity.dot(crease);
                        normal = Vec3::ZERO;
                    } else if previous_normal == normal && self.velocity.dot(normal).abs() < 0.001 {
                        self.velocity += normal * (0.0001 * self.velocity.length());
                        normal = Vec3::ZERO;
                    }
                }
                blocked += 1;
                previous_normal = normal;
            } else {
                self.origin = end;
                blocked = 0;
            }
            if fraction == 1.0 {
                break;
            }
            time -= time * fraction;
            self.velocity -= self.velocity.dot(normal) * normal;
        }
        if self.skimming > 0.0 {
            self.velocity = skimming_velocity;
            self.skimming = (self.skimming - dt).max(0.0);
        }
        self.velocity.z -= half_gravity;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A flat floor at z = 0 and, optionally, a solid block in front: x
    /// from 100 to 200, from the floor up to `wall_height`.
    fn world(wall_height: f32) -> impl Fn(Vec3, Vec3, Vec3, Vec3) -> Trace {
        move |start: Vec3, end: Vec3, mins: Vec3, maxs: Vec3| {
            let mut best = Trace { fraction: 1.0, end: end.into(), normal: [0.0; 3], start_solid: false, all_solid: false, surface_flags: 0, contents: 0 };
            let mut solid = |lo: Vec3, hi: Vec3| {
                let (lo, hi) = (lo - maxs, hi - mins);
                let inside = |p: Vec3| p.cmpgt(lo).all() && p.cmplt(hi).all();
                if inside(start) {
                    best.start_solid = true;
                    return;
                }
                // Sample the move finely: enough for these tests.
                let steps = 4000;
                for i in 1..=steps {
                    let f = i as f32 / steps as f32;
                    if f >= best.fraction {
                        break;
                    }
                    if inside(start + (end - start) * f) {
                        let f = (i - 1) as f32 / steps as f32;
                        let p = start + (end - start) * f;
                        let n = if p.z >= hi.z { Vec3::Z } else if p.x <= lo.x { -Vec3::X } else { Vec3::X };
                        best = Trace { fraction: f, end: p.into(), normal: n.into(), ..best };
                        break;
                    }
                }
            };
            solid(Vec3::new(-4096.0, -4096.0, -64.0), Vec3::new(4096.0, 4096.0, 0.0));
            if wall_height > 0.0 {
                solid(Vec3::new(100.0, -4096.0, 0.0), Vec3::new(200.0, 4096.0, wall_height));
            }
            best
        }
    }

    fn dry(_: Vec3) -> i32 {
        0
    }

    fn run(player: &mut Player, input: Input, seconds: f32, trace: &TraceFn) {
        run_in(player, input, seconds, &Env { trace, contents: &dry });
    }

    fn run_in(player: &mut Player, input: Input, seconds: f32, env: &Env) {
        let dt = 1.0 / 125.0;
        for _ in 0..(seconds / dt) as usize {
            player.frame(&input, dt, &Params::default(), env);
        }
    }

    /// A floor at z = 0 and a wall whose face looks down -X at x = 100.
    fn floor_and_wall() -> rexuiz_assets::collision::Collision {
        use rexuiz_assets::bsp::CONTENTS_SOLID;
        let mut c = rexuiz_assets::collision::Collision::default();
        c.add_box([-4096.0, -4096.0, -64.0], [4096.0, 4096.0, 0.0], CONTENTS_SOLID);
        c.add_box([100.0, -4096.0, 0.0], [200.0, 4096.0, 4096.0], CONTENTS_SOLID);
        c
    }

    /// `frames` frames of 8 ms with `input`.
    fn hold(player: &mut Player, input: Input, frames: usize, p: &Params, env: &Env) {
        for _ in 0..frames {
            player.frame(&input, 0.008, p, env);
        }
    }

    #[test]
    fn a_double_jump_needs_the_key_pressed_again_and_works_once() {
        let c = floor_and_wall();
        let trace = |s: Vec3, e: Vec3, mins: Vec3, maxs: Vec3| c.trace(s.into(), e.into(), mins.into(), maxs.into(), crate::movers::PLAYER_MASK);
        let env = Env { trace: &trace, contents: &dry };
        let jump = Input { jump: true, ..Default::default() };
        for on in [false, true] {
            let p = Params { doublejump: on, ..Params::default() };
            let mut player = Player::new(Vec3::new(0.0, 0.0, 24.03));
            hold(&mut player, Input::default(), 5, &p, &env);
            assert!(player.on_ground);
            // Holding the key after the jump does nothing.
            hold(&mut player, jump, 30, &p, &env);
            assert!(!player.on_ground && player.velocity.z < 150.0);
            hold(&mut player, Input::default(), 1, &p, &env);
            hold(&mut player, jump, 1, &p, &env);
            if on {
                assert!(player.jump_voice && player.smoke[1].is_some());
                assert!((player.velocity.z - (400.0 - 800.0 * 0.008)).abs() < 0.01, "{}", player.velocity.z);
                // Once until the ground: rising under 150 again, refused.
                hold(&mut player, Input::default(), 50, &p, &env);
                hold(&mut player, jump, 1, &p, &env);
                assert!(!player.jump_voice && player.velocity.z < 150.0, "{}", player.velocity.z);
            } else {
                assert!(!player.jump_voice && player.velocity.z < 150.0);
            }
        }
    }

    #[test]
    fn a_wall_jump_pushes_off_the_wall_once_a_second() {
        let c = floor_and_wall();
        let trace = |s: Vec3, e: Vec3, mins: Vec3, maxs: Vec3| c.trace(s.into(), e.into(), mins.into(), maxs.into(), crate::movers::PLAYER_MASK);
        let env = Env { trace: &trace, contents: &dry };
        let p = Params { walljump: true, ..Params::default() };
        // In the air, 5 units from the wall, falling and moving into it.
        let mut player = Player::new(Vec3::new(79.0, 0.0, 200.0));
        player.velocity = Vec3::new(100.0, 50.0, -100.0);
        player.frame(&Input { jump: true, ..Default::default() }, 0.008, &p, &env);
        assert!(player.jump_voice);
        let (at, normal, count) = player.smoke[0].unwrap();
        assert!((normal + Vec3::X).length() < 1e-4 && count == 10.0 && at.x > 79.0, "{at} {normal}");
        // The speed into the wall is gone, then 133.7 out of it, all / 1.15
        // across, and 1.5 jumps up.
        assert!((player.velocity.x + 133.7 / 1.15).abs() < 0.5, "{}", player.velocity);
        assert!((player.velocity.y - 50.0 / 1.15).abs() < 0.5, "{}", player.velocity);
        assert!((player.velocity.z - (450.0 - 800.0 * 0.008)).abs() < 0.01, "{}", player.velocity);
        // Back at the wall at once: the same wall waits a whole second.
        player.origin.x = 79.0;
        player.frame(&Input { jump: true, ..Default::default() }, 0.008, &p, &env);
        assert!(!player.jump_voice);
        // Off unless enabled.
        let mut player = Player::new(Vec3::new(79.0, 0.0, 200.0));
        player.frame(&Input { jump: true, ..Default::default() }, 0.008, &Params::default(), &env);
        assert!(!player.jump_voice && player.velocity.x == 0.0);
    }

    #[test]
    fn a_double_tap_dodges_that_way() {
        let c = floor_and_wall();
        let trace = |s: Vec3, e: Vec3, mins: Vec3, maxs: Vec3| c.trace(s.into(), e.into(), mins.into(), maxs.into(), crate::movers::PLAYER_MASK);
        let env = Env { trace: &trace, contents: &dry };
        let p = Params { dodging: true, ..Params::default() };
        let right = Input { side: 350.0, ..Default::default() };
        let tap = |player: &mut Player, p: &Params, gap: usize| {
            hold(player, Input::default(), 5, p, &env);
            hold(player, right, 2, p, &env);
            hold(player, Input::default(), gap, p, &env);
            player.frame(&right, 0.008, p, &env);
        };
        let mut player = Player::new(Vec3::new(-500.0, 0.0, 24.03));
        tap(&mut player, &p, 10);
        // Yaw 0: right is -Y.
        assert!(player.jump_voice && !player.on_ground);
        assert!((player.velocity.y + 600.0).abs() < 1.0 && player.velocity.z > 150.0, "{}", player.velocity);
        // Too slow a second tap (over 0.2 s) does nothing, nor does it off.
        for (p, gap) in [(p, 30), (Params::default(), 10)] {
            let mut player = Player::new(Vec3::new(-500.0, 0.0, 24.03));
            tap(&mut player, &p, gap);
            assert!(!player.jump_voice && player.velocity.z <= 0.0, "{}", player.velocity);
        }
    }

    #[test]
    fn another_player_blocks_the_way_and_can_be_stood_on() {
        use crate::movers::PLAYER_MASK;
        use rexuiz_assets::bsp::CONTENTS_SOLID;
        use rexuiz_assets::collision::{Collision, CONTENTS_BODY};
        // A floor, and a player standing at x = 200 as a body box.
        let mut collision = Collision::default();
        collision.add_box([-4096.0, -4096.0, -64.0], [4096.0, 4096.0, 0.0], CONTENTS_SOLID);
        let other = Vec3::new(200.0, 0.0, 24.0);
        collision.add_box((other + STAND_MINS).into(), (other + STAND_MAXS).into(), CONTENTS_BODY);
        let trace = |s: Vec3, e: Vec3, mins: Vec3, maxs: Vec3| collision.trace(s.into(), e.into(), mins.into(), maxs.into(), PLAYER_MASK);
        let mut player = Player::new(Vec3::new(0.0, 0.0, 24.1));
        run(&mut player, Input { forward: 400.0, ..Default::default() }, 1.0, &trace);
        // Stopped with the two boxes touching: 200 - 16 - 16 = 168.
        assert!((player.origin.x - 168.0).abs() < 0.1, "{:?}", player.origin);
        // Dropped on top, it stands on the other player's head.
        let mut player = Player::new(other + Vec3::Z * 200.0);
        run(&mut player, Input::default(), 1.0, &trace);
        assert!(player.on_ground);
        assert!((player.origin.z - (24.0 + 45.0 + 24.0)).abs() < 0.1, "{:?}", player.origin);
        // Items fall through: they trace with CONTENTS_SOLID only.
        let item = collision.trace((other + Vec3::Z * 200.0).into(), (other - Vec3::Z * 100.0).into(), [0.0; 3], [0.0; 3], CONTENTS_SOLID);
        assert!(item.end[2].abs() < 0.1, "{:?}", item.end);
    }

    #[test]
    fn the_hook_reels_the_player_up_to_its_anchor() {
        let trace = world(0.0);
        let anchor = Vec3::new(0.0, 0.0, 600.0);
        let mut player = Player::new(Vec3::new(0.0, 0.0, 24.0));
        let hooked = Input { hook: Some(anchor), ..Default::default() };
        run(&mut player, hooked, 0.008, &trace);
        // Measured at once (576), then reeled in by 2000 units/s.
        assert!((player.rope_length - (576.0 - 16.0)).abs() < 0.1, "{}", player.rope_length);
        // Pulled up like a spring: at most 2000 units/s² against gravity's
        // 800, so it swings past and back around the anchor.
        let mut highest = player.origin.z;
        for _ in 0..250 {
            run(&mut player, hooked, 0.008, &trace);
            highest = highest.max(player.origin.z);
        }
        assert_eq!(player.rope_length, 50.0);
        assert!(highest > anchor.z - 100.0, "{highest}");
        assert!(!player.on_ground);
        // Crouching keeps the rope's length: no more reeling in.
        let mut player = Player::new(Vec3::new(0.0, 0.0, 24.0));
        run(&mut player, Input { hook: Some(anchor), crouch: true, ..Default::default() }, 1.0, &trace);
        assert!((player.rope_length - 576.0).abs() < 0.1, "{}", player.rope_length);
        // Let go: the length is forgotten.
        run(&mut player, Input::default(), 0.008, &trace);
        assert_eq!(player.rope_length, -1.0);
    }

    #[test]
    fn a_pushed_player_slides_to_a_full_stop() {
        // Players at spawn points are only simulated while moving: friction
        // must bring them exactly to a stop on the ground.
        let trace = world(0.0);
        let mut player = Player::new(Vec3::new(0.0, 0.0, 24.1));
        run(&mut player, Input::default(), 0.2, &trace);
        player.velocity += Vec3::new(400.0, 0.0, 300.0);
        player.on_ground = false;
        run(&mut player, Input::default(), 3.0, &trace);
        assert!(player.on_ground, "{player:?}");
        // Gravity keeps a small downward speed on the ground.
        assert_eq!(player.velocity.truncate(), glam::Vec2::ZERO, "{player:?}");
        assert!(player.origin.x > 100.0, "{player:?}");
    }

    #[test]
    fn a_tossed_corpse_falls_and_stops_dead_on_the_floor() {
        let trace = world(0.0);
        let contents = |_: Vec3| 0;
        let env = Env { trace: &trace, contents: &contents };
        let (mins, maxs) = (STAND_MINS, Vec3::new(16.0, 16.0, 5.0));
        let mut corpse = Player::new(Vec3::new(0.0, 0.0, 100.0));
        corpse.velocity = Vec3::new(300.0, 0.0, 0.0);
        for _ in 0..125 {
            corpse.toss(0.008, 800.0, mins, maxs, &env);
        }
        // No sliding: stopped where it landed, its feet on the floor.
        assert!(corpse.on_ground && corpse.velocity == Vec3::ZERO, "{corpse:?}");
        assert!((corpse.origin.z - 24.0).abs() < 0.1, "{corpse:?}");
        let x = corpse.origin.x;
        assert!(x > 100.0 && x < 200.0, "{x}");
        // A sideways push does not move it; an upward one does.
        corpse.velocity = Vec3::new(500.0, 0.0, 0.0);
        corpse.toss(0.008, 800.0, mins, maxs, &env);
        assert_eq!(corpse.origin.x, x);
        corpse.velocity = Vec3::new(500.0, 0.0, 200.0);
        corpse.toss(0.008, 800.0, mins, maxs, &env);
        assert!(!corpse.on_ground && corpse.origin.x > x);
    }

    #[test]
    fn a_ladder_holds_the_player_and_looking_up_climbs() {
        let trace = world(0.0);
        let mut player = Player::new(Vec3::new(0.0, 0.0, 300.0));
        // Hanging on with no key: friction stops the fall.
        run(&mut player, Input { ladder: true, ..Default::default() }, 1.0, &trace);
        assert!(player.velocity.length() < 1.0, "{:?}", player.velocity);
        assert!(player.origin.z > 290.0, "{:?}", player.origin);
        // Forward while looking up climbs at up to sv_maxspeed.
        let climb = Input { ladder: true, forward: 400.0, pitch: 89f32.to_radians(), ..Default::default() };
        let z = player.origin.z;
        run(&mut player, climb, 1.0, &trace);
        assert!(player.origin.z > z + 300.0, "{:?}", player.origin);
        assert!(player.velocity.length() <= 400.0 + 1.0, "{:?}", player.velocity);
        // Let go: gravity is back, from 400 up to about 400 down in a
        // second.
        run(&mut player, Input::default(), 1.0, &trace);
        assert!(player.velocity.z < -300.0, "{:?}", player.velocity);
    }

    #[test]
    fn a_player_falls_to_the_floor_and_stands() {
        let trace = world(0.0);
        let mut player = Player::new(Vec3::new(0.0, 0.0, 100.0));
        run(&mut player, Input::default(), 1.0, &trace);
        assert!(player.on_ground);
        assert!((player.origin.z - 24.0).abs() < 0.5, "{:?}", player.origin);
    }

    #[test]
    fn walking_reaches_max_speed_and_friction_stops() {
        let trace = world(0.0);
        let mut player = Player::new(Vec3::new(-2000.0, 0.0, 24.1));
        run(&mut player, Input { forward: 400.0, ..Default::default() }, 1.0, &trace);
        assert!((player.velocity.x - 400.0).abs() < 1.0, "{:?}", player.velocity);
        run(&mut player, Input::default(), 1.0, &trace);
        assert_eq!(player.velocity.x, 0.0);
    }

    #[test]
    fn a_jump_lasts_as_long_as_its_velocity_allows() {
        let trace = world(0.0);
        let mut player = Player::new(Vec3::new(0.0, 0.0, 24.1));
        run(&mut player, Input::default(), 0.1, &trace);
        let env = Env { trace: &trace, contents: &dry };
        player.frame(&Input { jump: true, ..Default::default() }, 0.008, &Params::default(), &env);
        let mut peak: f32 = 0.0;
        let mut air_time: f32 = 0.0;
        while !player.on_ground || air_time < 0.1 {
            player.frame(&Input::default(), 0.008, &Params::default(), &env);
            peak = peak.max(player.origin.z - 24.0);
            air_time += 0.008;
            assert!(air_time < 2.0);
        }
        // v^2 / 2g = 56.25 units, v / g * 2 = 0.75 s.
        assert!((peak - 56.25).abs() < 2.0, "peak {peak}");
        assert!((air_time - 0.75).abs() < 0.05, "air time {air_time}");
    }

    #[test]
    fn skimming_keeps_the_speed_of_a_landing_against_a_wall() {
        let c = floor_and_wall();
        let trace = |s: Vec3, e: Vec3, mins: Vec3, maxs: Vec3| c.trace(s.into(), e.into(), mins.into(), maxs.into(), crate::movers::PLAYER_MASK);
        let env = Env { trace: &trace, contents: &dry };
        for time in [0.0, 0.25] {
            let p = Params { skimming_time: time, ..Params::default() };
            // Falling fast onto the floor, then into the wall at x = 100.
            let mut player = Player::new(Vec3::new(60.0, 0.0, 54.0));
            player.velocity = Vec3::new(300.0, 0.0, -400.0);
            hold(&mut player, Input::default(), 20, &p, &env);
            assert!(player.on_ground && player.origin.x > 83.0, "{player:?}");
            if time == 0.0 {
                assert_eq!((player.velocity.x, player.skimming), (0.0, 0.0));
            } else {
                // Still running into it: the wall did not take the speed.
                assert!(player.skimming > 0.0 && player.velocity.x > 100.0, "{player:?}");
                hold(&mut player, Input::default(), 40, &p, &env);
                assert_eq!((player.velocity.x, player.skimming), (0.0, 0.0));
            }
        }
    }

    #[test]
    fn a_low_step_is_climbed_but_a_high_wall_stops() {
        let walk = Input { forward: 400.0, ..Default::default() };
        let step = world(20.0);
        let mut player = Player::new(Vec3::new(0.0, 0.0, 24.1));
        run(&mut player, walk, 1.0, &step);
        assert!(player.origin.x > 200.0 && player.on_ground, "{:?}", player.origin);
        let wall = world(64.0);
        let mut player = Player::new(Vec3::new(0.0, 0.0, 24.1));
        run(&mut player, walk, 1.0, &wall);
        assert!(player.origin.x < 100.0 - 16.0 + 0.5, "{:?}", player.origin);
    }

    #[test]
    fn water_friction_may_follow_the_water_level() {
        // Deep water; one frame of a sideways glide, fully under.
        let trace = world(0.0);
        let water = |p: Vec3| if p.z < 400.0 { rexuiz_assets::collision::CONTENTS_WATER } else { 0 };
        let env = Env { trace: &trace, contents: &water };
        let glide = |use_level: bool| {
            let mut player = Player::new(Vec3::new(0.0, 0.0, 200.0));
            player.frame(&Input::default(), 0.01, &Params::default(), &env);
            assert_eq!(player.water_level, WATER_SUBMERGED);
            player.velocity = Vec3::new(100.0, 0.0, 0.0);
            let p = Params { water_friction_use_waterlevel: use_level, ..Params::default() };
            player.frame(&Input::default(), 0.01, &p, &env);
            player.velocity.x
        };
        // 1 − 0.01 × 7, and twice the friction at level 3.
        assert!((glide(false) - 93.0).abs() < 0.01, "{}", glide(false));
        assert!((glide(true) - 86.0).abs() < 0.01, "{}", glide(true));
    }

    #[test]
    fn players_sink_slowly_in_water_and_swim_up() {
        // Water from the floor up to z = 200.
        let trace = world(0.0);
        let water = |p: Vec3| if p.z < 200.0 { rexuiz_assets::collision::CONTENTS_WATER } else { 0 };
        let env = Env { trace: &trace, contents: &water };
        let mut player = Player::new(Vec3::new(0.0, 0.0, 150.0));
        run_in(&mut player, Input::default(), 0.5, &env);
        assert_eq!(player.water_level, WATER_SUBMERGED);
        // Sinking tends to 60 units/s instead of falling at 800.
        assert!(player.velocity.z < 0.0 && player.velocity.z > -61.0, "{:?}", player.velocity);
        run_in(&mut player, Input { jump: true, ..Default::default() }, 1.0, &env);
        assert!(player.origin.z > 170.0 && player.water_level <= WATER_SWIMMING, "{:?}", player.origin);
    }

    #[test]
    fn a_teleport_locks_movement_briefly() {
        let trace = world(0.0);
        let mut player = Player::new(Vec3::new(-2000.0, 0.0, 24.1));
        player.teleport(Vec3::new(-2000.0, 0.0, 24.1), Vec3::ZERO, 0.1);
        run(&mut player, Input { forward: 400.0, ..Default::default() }, 0.08, &trace);
        assert_eq!(player.velocity.truncate().length(), 0.0);
        run(&mut player, Input { forward: 400.0, ..Default::default() }, 0.1, &trace);
        assert!(player.velocity.x > 0.0);
    }

    #[test]
    fn crouching_lowers_the_eye_and_halves_the_speed() {
        let trace = world(0.0);
        let mut player = Player::new(Vec3::new(-2000.0, 0.0, 24.1));
        run(&mut player, Input { forward: 400.0, crouch: true, ..Default::default() }, 1.0, &trace);
        assert!((player.velocity.x - 200.0).abs() < 1.0);
        assert!((player.eye().z - player.origin.z - 15.0).abs() < 1e-3);
    }
}

/// Real-map check, run with `cargo test -p rexuiz-viewer -- --ignored`:
/// needs the installed game data.
#[cfg(test)]
mod real_map {
    use super::*;
    use rexuiz_assets::bsp::CONTENTS_SOLID;
    use rexuiz_assets::collision::CONTENTS_PLAYERCLIP;
    use rexuiz_assets::{Map, ShaderLibrary, Vfs};

    #[test]
    #[ignore = "needs the Rexuiz game data"]
    fn players_land_and_walk_from_every_spawn_point_of_accident() {
        let mut vfs = Vfs::new();
        for dir in rexuiz_assets::default_game_dirs() {
            vfs.mount_game_dir(&dir).unwrap();
        }
        let map = Map::load(&vfs, &ShaderLibrary::load(&vfs), "accident").unwrap();
        let trace = |s: Vec3, e: Vec3, mins: Vec3, maxs: Vec3| {
            map.collision.trace(s.into(), e.into(), mins.into(), maxs.into(), CONTENTS_SOLID | CONTENTS_PLAYERCLIP)
        };
        let contents = |p: Vec3| map.collision.point_contents(p.into());
        let env = Env { trace: &trace, contents: &contents };
        let lowest = map.bsp.models[0].mins[2];
        let spawns: Vec<_> = map
            .entities
            .iter()
            .filter(|e| e.classname().starts_with("info_player_"))
            .filter_map(|e| Some((e.vec3("origin")?, e.float("angle").unwrap_or(0.0))))
            .collect();
        assert!(!spawns.is_empty());
        let p = Params::default();
        let dt = 1.0 / 125.0;
        for (origin, angle) in spawns {
            let mut player = Player::new(Vec3::from(origin) + Vec3::Z);
            let mut landed = false;
            for _ in 0..250 {
                player.frame(&Input::default(), dt, &p, &env);
                landed |= player.on_ground;
            }
            assert!(landed, "never landed from {origin:?}: {:?}", player.origin);
            // Standing still must stay still.
            // (The vertical speed keeps the -3.2 left by the second half of
            // gravity, as in the QuakeC.)
            for _ in 0..250 {
                player.frame(&Input::default(), dt, &p, &env);
            }
            assert!(player.velocity.truncate().length() < 1.0, "drifts from {origin:?}: {:?}", player.velocity);
            // Run and jump in a slowly turning circle for 6 seconds.
            for i in 0..750 {
                let input = Input {
                    forward: 400.0,
                    yaw: angle.to_radians() + i as f32 * 0.004,
                    jump: i % 100 < 5,
                    ..Default::default()
                };
                player.frame(&input, dt, &p, &env);
                assert!(player.origin.z > lowest, "fell out of the map from {origin:?}");
                assert!(player.fits(&trace), "stuck in a wall from {origin:?} at {:?}", player.origin);
            }
            println!("{origin:?} -> {:?}, speed {:.0}", player.origin, player.velocity.truncate().length());
        }
    }
}
