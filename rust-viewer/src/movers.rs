//! Moving brush entities, ported from Rexuiz's QuakeC
//! (`1vs1/qcsrc/server/func.qc` and `trigger.qc`): doors (`func_door`,
//! `func_door_rotating`), lifts (`func_plat`), buttons (`func_button`),
//! `func_rotating`, `func_bobbing`, and `trigger_multiple`/`trigger_once`
//! that use their targets.
//!
//! Movers push and carry the player as `MOVETYPE_PUSH` does in
//! DarkPlacesRM: a player standing on a mover moves with it, a player in
//! the way is pushed, and a mover that cannot push reacts as its
//! `blocked` function does, crushing included: [`Movers::update`] returns
//! the damage for [`crate::health::Health`]. A blocked mover deals its
//! damage on every step (1/125 s) as DarkPlacesRM does on every server
//! frame. Not ported: shootable doors and buttons, keys, team triggers, `func_train`,
//! `func_door_secret` and the bidirectional rotating door flags.
//!
//! Sounds, on `CHAN_TRIGGER` from the mover's centre: doors and lifts
//! sound as they start and as they stop, buttons as they are pressed;
//! [`Movers::take_sounds`] gives them. `func_rotating`'s `noise` loops in
//! place and `func_bobbing`'s plays from it ([`Movers::ambients`]).

use glam::{Mat3, Vec3};
use rexuiz_assets::bsp::CONTENTS_SOLID;
use rexuiz_assets::collision::{Collision, Trace, CONTENTS_BODY, CONTENTS_PLAYERCLIP};
use rexuiz_assets::entities::Entity;
use rexuiz_assets::Map;

use crate::player::{Player, STAND_MINS};

/// `sys_ticrate`: the shortest move.
const TICRATE: f32 = 1.0 / 30.0;
/// `sv_door_trigger_field`: how far around a door its touch field reaches.
const DOOR_FIELD: Vec3 = Vec3::new(60.0, 60.0, 8.0);
/// `g_trigger_wait_default`.
const TRIGGER_WAIT: f32 = 0.2;
const DOOR_TOGGLE: i32 = 32;
const DOOR_DONT_LINK: i32 = 4;
const DOOR_START_OPEN: i32 = 1;
const PLAT_LOW_TRIGGER: i32 = 1;
const PLAT_NO_TRIGGER: i32 = 8;
const PLAT_REVERSIBLE: i32 = 16;
/// Contents that stop players.
/// Damage of crushers (`dmg = 10000` in QuakeC).
const CRUSH: f32 = 10000.0;

/// What stops a player: solid brushes, player clips and other players
/// (`MOVE_NORMAL` against `SUPERCONTENTS_BODY` in DarkPlacesRM).
pub const PLAYER_MASK: i32 = CONTENTS_SOLID | CONTENTS_PLAYERCLIP | CONTENTS_BODY;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum State {
    Bottom,
    Up,
    Top,
    Down,
}

/// What happens when a move ends or a timer fires.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Step {
    /// `func_door_hit_top`, `func_door_go_down`, `func_door_hit_bottom`.
    DoorTop,
    DoorClose,
    DoorBottom,
    /// `func_plat_go_up`, `func_plat_hit_top`, `func_plat_go_down`,
    /// `func_plat_hit_bottom`.
    PlatGoUp,
    PlatTop,
    PlatGoDown,
    PlatBottom,
    /// `func_button_wait`, `func_button_return`, `func_button_done`.
    ButtonTop,
    ButtonReturn,
    ButtonBottom,
}

#[derive(Debug, Clone)]
enum Kind {
    /// `pos1` is closed, `pos2` open: origins, or angles for a rotating door.
    Door {
        group: usize,
        /// Opens with touching doors of the same class (no `DOOR_DONT_LINK`).
        link: bool,
        rotating: bool,
        pos1: Vec3,
        pos2: Vec3,
        speed: f32,
        wait: f32,
        toggle: bool,
        /// Damage to a player in the way (`dmg`); 0 for a door that
        /// reverses instead.
        dmg: f32,
    },
    /// `pos1` is the top, `pos2` the bottom. `dmg` as for doors; `kills`
    /// (spawnflags 4) crushes whatever is in the way and keeps trying.
    Plat { pos1: Vec3, pos2: Vec3, speed: f32, field: Option<(Vec3, Vec3)>, field_wait: f32, delay: f32, dmg: f32, kills: bool },
    /// `delay`: seconds before its targets are used.
    Button { pos1: Vec3, pos2: Vec3, speed: f32, wait: f32, movedir: Vec3, target: String, touch: bool, delay: f32 },
    /// Degrees per second around (pitch, yaw, roll).
    Rotating { avelocity: Vec3 },
    /// Moves `offset * sin(time * cnt + phase)` around `center`.
    Bobbing { center: Vec3, offset: Vec3, cnt: f32, phase: f32 },
    /// Moved by the server alone, if at all (`func_wall`...).
    Still,
}

#[derive(Debug, Clone, Copy)]
struct Motion {
    to_origin: Vec3,
    to_angles: Vec3,
    velocity: Vec3,
    avelocity: Vec3,
    time_left: f32,
    then: Step,
}

/// One brush entity that moves.
pub struct Mover {
    /// Brush model index in the map (`*N`).
    pub model: usize,
    /// Whether it is drawn, and whether it blocks. In a server's game,
    /// as the server's entities say ([`Movers::follow`]).
    pub shown: bool,
    pub solid: bool,
    /// Never blocks (`func_illusionary`). DarkPlacesRM's clients do not
    /// know and stop there for a moment ("MISPREDICTED", `func.qc`).
    passable: bool,
    kind: Kind,
    state: State,
    /// Position and angles (pitch, yaw, roll in degrees). Brush models
    /// with an `origin` key are stored around (0, 0, 0) and placed there;
    /// the others are stored in place, with `origin` starting at zero.
    origin: Vec3,
    angles: Vec3,
    motion: Option<Motion>,
    timer: Option<(f32, Step)>,
    collision: Collision,
    local_mins: Vec3,
    local_maxs: Vec3,
    targetname: Option<String>,
    /// Played as it starts moving (`noise2` of doors, `noise` of plats
    /// and buttons) and as it stops (`noise1`).
    noise_move: Option<String>,
    noise_stop: Option<String>,
    /// `noise` of `func_rotating` and `func_bobbing`.
    ambient: Option<String>,
}

/// A sound for the caller to play (see [`Movers::take_sounds`]).
#[derive(Debug, Clone, PartialEq)]
pub struct MoverSound {
    /// Index in [`Movers::movers`].
    pub mover: usize,
    pub name: String,
}

/// A sound playing from the map's start (see [`Movers::ambients`]).
#[derive(Debug, Clone, PartialEq)]
pub enum Ambient {
    /// `ambientsound`: a static looping sound at a point.
    Static { name: String, at: Vec3 },
    /// A sound of mover `mover`, following it.
    Mover { mover: usize, name: String },
}

/// A touch volume that uses its targets.
struct TouchTrigger {
    brushes: Collision,
    mins: Vec3,
    maxs: Vec3,
    target: String,
    /// Seconds between uses; negative fires once.
    wait: f32,
    ready_at: f32,
    /// Seconds from a touch to the use of its targets.
    delay: f32,
}

pub struct Movers {
    pub movers: Vec<Mover>,
    triggers: Vec<TouchTrigger>,
    /// Touch fields of door groups: bounds and the group's first door.
    door_fields: Vec<(Vec3, Vec3, usize)>,
    time: f32,
    sounds: Vec<MoverSound>,
    /// Target names used since the last call to [`Movers::take_used`],
    /// for the other entities they name (speakers).
    used: Vec<String>,
    /// Uses waiting for their time (`DelayedUse` entities).
    delayed: Vec<(f32, String)>,
}

/// Rotation of Quake angles (pitch, yaw, roll in degrees) for brush
/// models: yaw around Z, pitch around Y (positive tilts +X down), roll
/// around X.
pub fn rotation(angles: Vec3) -> Mat3 {
    Mat3::from_cols_array_2d(&rexuiz_assets::collision::rotation(angles.into()))
}

/// `makevectors(angles)` forward vector.
fn forward(angles: Vec3) -> Vec3 {
    rotation(Vec3::new(angles.x, angles.y, 0.0)) * Vec3::X
}

/// Entity angles from `angles` or `angle`, as DarkPlacesRM loads them.
fn entity_angles(e: &Entity) -> Vec3 {
    e.vec3("angles").map(Vec3::from).unwrap_or_else(|| Vec3::new(0.0, e.float("angle").unwrap_or(0.0), 0.0))
}

impl Mover {
    /// World-space transform: `origin + rotation * local`.
    /// Put it where a server has it: `origin` and `angles` (pitch, yaw,
    /// roll, degrees) as the entity's, in the convention of the fields.
    pub fn set_transform(&mut self, origin: Vec3, angles: Vec3) {
        self.origin = origin;
        self.angles = angles;
    }

    pub fn transform(&self) -> (Vec3, Mat3) {
        (self.origin, rotation(self.angles))
    }

    /// Where its sounds come from: the centre of its bounds
    /// (`soundfromcenter` of brush models in DarkPlacesRM).
    pub fn sound_origin(&self) -> Vec3 {
        let (lo, hi) = self.bounds();
        (lo + hi) * 0.5
    }

    /// Bounds in world space, enlarged to cover any rotation.
    fn bounds(&self) -> (Vec3, Vec3) {
        if self.angles == Vec3::ZERO && !matches!(self.kind, Kind::Rotating { .. } | Kind::Door { rotating: true, .. }) {
            return (self.origin + self.local_mins, self.origin + self.local_maxs);
        }
        let radius = self.local_mins.abs().max(self.local_maxs.abs()).length();
        (self.origin - Vec3::splat(radius), self.origin + Vec3::splat(radius))
    }

    /// Trace in world space, through this mover only.
    fn trace(&self, start: Vec3, end: Vec3, mins: Vec3, maxs: Vec3, mask: i32) -> Trace {
        let (lo, hi) = self.bounds();
        let (slo, shi) = (start.min(end) + mins, start.max(end) + maxs);
        if !self.solid || shi.cmplt(lo).any() || slo.cmpgt(hi).any() {
            return Trace::miss(end.into());
        }
        self.collision.trace_placed(self.origin.into(), self.angles.into(), start.into(), end.into(), mins.into(), maxs.into(), |c| c & mask != 0)
    }

    fn overlaps(&self, origin: Vec3, mins: Vec3, maxs: Vec3) -> bool {
        self.trace(origin, origin, mins, maxs, PLAYER_MASK).start_solid
    }

    /// `func_calc_move`: head to `to_origin` and `to_angles` at `speed`
    /// units (or degrees) per second, then run `then`.
    fn calc_move(&mut self, to_origin: Vec3, to_angles: Vec3, speed: f32, then: Step) {
        let time = if to_origin == self.origin {
            if to_angles == self.angles { TICRATE } else { (to_angles - self.angles).length() / speed }
        } else {
            ((to_origin - self.origin).length() / speed).max(TICRATE)
        };
        if speed <= 0.0 || time <= 0.0 {
            self.motion = Some(Motion { to_origin, to_angles, velocity: Vec3::ZERO, avelocity: Vec3::ZERO, time_left: 0.0, then });
            return;
        }
        self.motion = Some(Motion {
            to_origin,
            to_angles,
            velocity: (to_origin - self.origin) / time,
            avelocity: (to_angles - self.angles) / time,
            time_left: time,
            then,
        });
        self.timer = None;
    }
}

impl Movers {
    /// The map's brush entities that move, by themselves, as in the
    /// viewer's own game.
    pub fn new(map: &Map) -> Self {
        Self::build(map, false)
    }

    /// Every brush entity of the map, none there until the server shows it
    /// ([`Movers::follow`]).
    pub fn on_server(map: &Map) -> Self {
        Self::build(map, true)
    }

    /// Take the server's brush entities, each its model, origin, angles
    /// and whether it blocks: these are there, no other.
    pub fn follow(&mut self, sent: impl Iterator<Item = (usize, Vec3, Vec3, bool, bool)>) {
        for m in &mut self.movers {
            (m.shown, m.solid) = (false, false);
        }
        for (model, origin, angles, shown, solid) in sent {
            if let Some(m) = self.movers.iter_mut().find(|m| m.model == model) {
                m.set_transform(origin, angles);
                m.shown |= shown;
                m.solid |= solid && !m.passable;
            }
        }
    }

    fn build(map: &Map, server: bool) -> Self {
        let mut movers = Vec::new();
        let mut triggers = Vec::new();
        for e in &map.entities {
            let Some(model) = e.get("model").and_then(|m| m.strip_prefix('*')).and_then(|m| m.parse::<usize>().ok())
            else {
                continue;
            };
            let Some(bounds) = map.bsp.models.get(model) else { continue };
            let (local_mins, local_maxs) = (Vec3::from(bounds.mins), Vec3::from(bounds.maxs));
            let size = local_maxs - local_mins;
            let origin = e.vec3("origin").map(Vec3::from).unwrap_or(Vec3::ZERO);
            let flags = e.float("spawnflags").unwrap_or(0.0) as i32;
            let speed_or = |default: f32| e.float("speed").filter(|&s| s != 0.0).unwrap_or(default);
            let wait_or = |default: f32| e.float("wait").filter(|&w| w != 0.0).unwrap_or(default);
            let dmg_key = e.float("dmg").unwrap_or(0.0).max(0.0);
            // `func_pos_setup` with `sv_gameplayfix_doorpositionq3 0`.
            let open_position = |movedir: Vec3, lip: f32| origin + movedir * size - lip * movedir;
            let mut angles = Vec3::ZERO;
            let mut state = State::Bottom;
            let mut at = origin;
            let (noise_move, noise_stop, ambient) = noises(e);
            let kind = match e.classname() {
                "func_door" => {
                    let movedir = forward(entity_angles(e));
                    let lip = e.float("lip").unwrap_or(8.0);
                    let (mut pos1, mut pos2) = (origin, open_position(movedir, lip));
                    if flags & DOOR_START_OPEN != 0 {
                        (pos1, pos2) = (pos2, pos1);
                        at = pos1;
                    }
                    Kind::Door {
                        group: usize::MAX,
                        link: flags & DOOR_DONT_LINK == 0,
                        rotating: false,
                        pos1,
                        pos2,
                        speed: speed_or(100.0),
                        wait: wait_or(3.0),
                        toggle: flags & DOOR_TOGGLE != 0,
                        // FUNC_DOOR_KEY_GOLD_OR_CRUSH: a crusher unless the
                        // door never closes (then it is a gold key door).
                        dmg: if flags & 8 != 0 && e.float("wait").unwrap_or(0.0) >= 0.0 { CRUSH } else { dmg_key },
                    }
                }
                "func_door_rotating" => {
                    let axis = if flags & 64 != 0 { Vec3::Z } else if flags & 128 != 0 { Vec3::X } else { Vec3::Y };
                    let yaw = match entity_angles(e).y {
                        0.0 => 90.0,
                        y => y,
                    };
                    let (mut pos1, mut pos2) = (Vec3::ZERO, axis * yaw);
                    if flags & DOOR_START_OPEN != 0 {
                        (pos1, pos2) = (pos2, Vec3::ZERO);
                        angles = pos1;
                    }
                    Kind::Door {
                        group: usize::MAX,
                        link: flags & DOOR_DONT_LINK == 0,
                        rotating: true,
                        pos1,
                        pos2,
                        speed: speed_or(50.0),
                        wait: wait_or(1.0),
                        toggle: flags & DOOR_TOGGLE != 0,
                        dmg: if flags & 8 != 0 { CRUSH } else { dmg_key },
                    }
                }
                "func_plat" => {
                    let pos1 = origin;
                    let pos2 = origin - Vec3::Z * (size.z - 8.0);
                    // The "start moving" field, made while the plat is up.
                    let field = (flags & PLAT_NO_TRIGGER == 0).then(|| {
                        let (abs_min, abs_max) = (origin + local_mins, origin + local_maxs);
                        let mut lo = abs_min + Vec3::new(25.0, 25.0, 0.0);
                        let mut hi = abs_max - Vec3::new(25.0, 25.0, -8.0);
                        lo.z = hi.z - (pos1.z - pos2.z + 8.0);
                        if flags & PLAT_LOW_TRIGGER != 0 {
                            hi.z = lo.z + 8.0;
                        }
                        if size.x <= 50.0 {
                            lo.x = (local_mins.x + local_maxs.x) / 2.0;
                            hi.x = lo.x + 1.0;
                        }
                        if size.y <= 50.0 {
                            lo.y = (local_mins.y + local_maxs.y) / 2.0;
                            hi.y = lo.y + 1.0;
                        }
                        (lo, hi)
                    });
                    // `func_plat_reset`: a targeted plat waits at the top.
                    if e.get("targetname").is_some() && flags & PLAT_REVERSIBLE == 0 {
                        state = State::Top;
                    } else {
                        at = pos2;
                    }
                    Kind::Plat {
                        pos1,
                        pos2,
                        speed: speed_or(150.0),
                        field,
                        field_wait: 0.0,
                        delay: e.float("delay").filter(|&d| d != 0.0).unwrap_or(2.0),
                        dmg: if flags & 4 != 0 { CRUSH } else { dmg_key },
                        kills: flags & 4 != 0,
                    }
                }
                "func_button" => {
                    let movedir = forward(entity_angles(e));
                    Kind::Button {
                        pos1: origin,
                        pos2: open_position(movedir, e.float("lip").unwrap_or(4.0)),
                        speed: speed_or(40.0),
                        wait: wait_or(1.0),
                        movedir,
                        target: e.get("target").unwrap_or("").to_string(),
                        // Buttons with health are shot, which needs weapons.
                        touch: e.float("health").unwrap_or(0.0) == 0.0,
                        delay: e.float("delay").unwrap_or(0.0),
                    }
                }
                "func_rotating" => {
                    let speed = speed_or(100.0);
                    let axis = if flags & 4 != 0 { Vec3::Z } else if flags & 8 != 0 { Vec3::X } else { Vec3::Y };
                    Kind::Rotating { avelocity: axis * speed }
                }
                "func_bobbing" => {
                    let height = e.float("height").filter(|&h| h != 0.0).unwrap_or(32.0);
                    let axis = if flags & 1 != 0 { Vec3::X } else if flags & 2 != 0 { Vec3::Y } else { Vec3::Z };
                    Kind::Bobbing {
                        center: origin,
                        offset: axis * height,
                        cnt: 360.0 / speed_or(4.0),
                        phase: e.float("phase").unwrap_or(0.0),
                    }
                }
                "trigger_multiple" | "trigger_once" => {
                    if let Some(target) = e.get("target") {
                        let wait = if e.classname() == "trigger_once" { -1.0 } else { wait_or(TRIGGER_WAIT) };
                        triggers.push(TouchTrigger {
                            brushes: Collision::model(&map.bsp, model),
                            mins: local_mins,
                            maxs: local_maxs,
                            target: target.to_string(),
                            wait,
                            ready_at: 0.0,
                            delay: e.float("delay").unwrap_or(0.0),
                        });
                    }
                    continue;
                }
                _ if server => Kind::Still,
                _ => continue,
            };
            movers.push(Mover {
                model,
                passable: matches!(e.classname(), "func_illusionary" | "func_clientillusionary"),
                shown: !server && !map.absent.contains(&model),
                solid: !server && !map.absent.contains(&model),
                kind,
                state,
                origin: at,
                angles,
                motion: None,
                timer: None,
                collision: Collision::model(&map.bsp, model),
                local_mins,
                local_maxs,
                targetname: e.get("targetname").map(str::to_string),
                noise_move,
                noise_stop,
                ambient,
            });
        }
        let door_fields = link_doors(&mut movers);
        Self { movers, triggers, door_fields, time: 0.0, sounds: Vec::new(), used: Vec::new(), delayed: Vec::new() }
    }

    /// The sounds that start with the map: `func_rotating`'s
    /// `ambientsound` at its `origin` key (the map's origin when it has
    /// none, as in QuakeC) and `func_bobbing`'s sound from the mover.
    pub fn ambients(&self) -> Vec<Ambient> {
        let mut out = Vec::new();
        for (i, m) in self.movers.iter().enumerate() {
            let Some(name) = m.ambient.clone() else { continue };
            match m.kind {
                // It turns in place: `origin` stays its `origin` key.
                Kind::Rotating { .. } => out.push(Ambient::Static { name, at: m.origin }),
                _ => out.push(Ambient::Mover { mover: i, name }),
            }
        }
        out
    }

    /// The sounds since the last call.
    pub fn take_sounds(&mut self) -> Vec<MoverSound> {
        std::mem::take(&mut self.sounds)
    }

    /// The target names used since the last call, in order.
    pub fn take_used(&mut self) -> Vec<String> {
        std::mem::take(&mut self.used)
    }

    /// Queue mover `i`'s sound for starting (`stop` false) or stopping.
    fn sound(&mut self, i: usize, stop: bool) {
        let m = &self.movers[i];
        if let Some(name) = if stop { &m.noise_stop } else { &m.noise_move } {
            self.sounds.push(MoverSound { mover: i, name: name.clone() });
        }
    }

    /// Trace through the world and every mover, as a player.
    pub fn trace(&self, world: &Collision, start: Vec3, end: Vec3, mins: Vec3, maxs: Vec3) -> Trace {
        self.trace_mask(world, start, end, mins, maxs, PLAYER_MASK)
    }

    /// [`Movers::trace`] with another contents mask, such as
    /// `CONTENTS_SOLID` alone for shots.
    pub fn trace_mask(&self, world: &Collision, start: Vec3, end: Vec3, mins: Vec3, maxs: Vec3, mask: i32) -> Trace {
        let mut best = world.trace(start.into(), end.into(), mins.into(), maxs.into(), mask);
        for mover in &self.movers {
            best.combine(&mover.trace(start, end, mins, maxs, mask));
        }
        best
    }

    /// Advance every mover by `dt`, pushing the player, then apply the
    /// player's touches. Returns the damage blocked crushers dealt the player.
    pub fn update(&mut self, dt: f32, player: Option<&mut Player>, world: &Collision) -> f32 {
        self.time += dt;
        // `trigger_delay_think`: the delayed uses now due, in order.
        let now = self.time;
        let (due, later): (Vec<_>, Vec<_>) = std::mem::take(&mut self.delayed).into_iter().partition(|(at, _)| *at <= now);
        self.delayed = later;
        for (_, target) in due {
            self.use_targets(&target);
        }
        let mut damage = 0.0;
        let mut player = player;
        for i in 0..self.movers.len() {
            // Timers first, like `think` functions.
            if let Some((at, step)) = self.movers[i].timer {
                if self.time >= at {
                    self.movers[i].timer = None;
                    self.run(i, step);
                }
            }
            let (to_origin, to_angles, arrived) = {
                let m = &mut self.movers[i];
                match (&m.kind, m.motion.as_mut()) {
                    (_, Some(motion)) => {
                        if motion.time_left <= dt {
                            (motion.to_origin, motion.to_angles, Some(motion.then))
                        } else {
                            motion.time_left -= dt;
                            (m.origin + motion.velocity * dt, m.angles + motion.avelocity * dt, None)
                        }
                    }
                    (Kind::Rotating { avelocity }, None) => {
                        (m.origin, (m.angles + *avelocity * dt).map(|a| a.rem_euclid(360.0)), None)
                    }
                    (Kind::Bobbing { center, offset, cnt, phase }, None) => {
                        let angle = (self.time * cnt + phase * 360.0).to_radians();
                        (*center + *offset * angle.sin(), m.angles, None)
                    }
                    _ => continue,
                }
            };
            if self.push(i, to_origin, to_angles, player.as_deref_mut(), world) {
                if let Some(step) = arrived {
                    self.movers[i].motion = None;
                    self.run(i, step);
                }
            } else {
                damage += self.blocked(i);
            }
        }
        if let Some(player) = player {
            self.touch(player);
        }
        damage
    }

    /// Move mover `i`, carrying a player standing on it and pushing one in
    /// its way. Returns false, with nothing moved, when the player cannot
    /// be pushed out of the way.
    fn push(&mut self, i: usize, to_origin: Vec3, to_angles: Vec3, player: Option<&mut Player>, world: &Collision) -> bool {
        let (old_origin, old_angles) = (self.movers[i].origin, self.movers[i].angles);
        if (to_origin, to_angles) == (old_origin, old_angles) {
            return true;
        }
        let Some(player) = player else {
            (self.movers[i].origin, self.movers[i].angles) = (to_origin, to_angles);
            return true;
        };
        let maxs = player.maxs();
        let below = player.origin - Vec3::Z;
        let ground = self.movers[i].trace(player.origin, below, STAND_MINS, maxs, PLAYER_MASK);
        let riding = ground.fraction < 1.0 && ground.normal[2] > 0.7;
        (self.movers[i].origin, self.movers[i].angles) = (to_origin, to_angles);
        if !riding && !self.movers[i].overlaps(player.origin, STAND_MINS, maxs) {
            return true;
        }
        // The player's origin follows the mover's motion.
        let turn = rotation(to_angles) * rotation(old_angles).transpose();
        let moved = to_origin + turn * (player.origin - old_origin);
        let fits = !self.trace(world, moved, moved, STAND_MINS, maxs).start_solid;
        if fits {
            player.origin = moved;
            return true;
        }
        (self.movers[i].origin, self.movers[i].angles) = (old_origin, old_angles);
        false
    }

    /// The player's touches: door fields, plat fields, buttons, triggers.
    fn touch(&mut self, player: &Player) {
        let (lo, hi) = (player.origin + STAND_MINS, player.origin + player.maxs());
        let inside = |mins: Vec3, maxs: Vec3| hi.cmpge(mins).all() && lo.cmple(maxs).all();
        let fields: Vec<usize> = self.door_fields.iter().filter(|f| inside(f.0, f.1)).map(|f| f.2).collect();
        for door in fields {
            self.fire_door(door);
        }
        for i in 0..self.movers.len() {
            match self.movers[i].kind {
                Kind::Plat { field: Some((fmin, fmax)), field_wait, delay, .. } if inside(fmin, fmax) => {
                    // `func_plat_center_touch`.
                    match self.movers[i].state {
                        State::Bottom => {
                            if field_wait < 0.0 {
                                if let Kind::Plat { field_wait, .. } = &mut self.movers[i].kind {
                                    *field_wait = self.time + delay;
                                }
                            } else if self.time > field_wait {
                                self.run(i, Step::PlatGoUp);
                            }
                        }
                        State::Top if self.movers[i].timer.is_some() => {
                            self.movers[i].timer = Some((self.time + 1.0, Step::PlatGoDown));
                        }
                        _ => {}
                    }
                }
                Kind::Button { touch: true, movedir, .. } => {
                    let near = self.movers[i].overlaps(player.origin, STAND_MINS - Vec3::ONE, player.maxs() + Vec3::ONE);
                    if near && player.velocity.dot(movedir) >= 0.0 {
                        self.fire_button(i);
                    }
                }
                _ => {}
            }
        }
        let mut fired = Vec::new();
        for t in &mut self.triggers {
            if t.ready_at >= 0.0
                && self.time >= t.ready_at
                && inside(t.mins, t.maxs)
                && t.brushes.touches(player.origin.into(), STAND_MINS.into(), player.maxs().into())
            {
                t.ready_at = if t.wait < 0.0 { -1.0 } else { self.time + t.wait };
                fired.push((t.target.clone(), t.delay));
            }
        }
        for (target, delay) in fired {
            self.use_targets_after(&target, delay);
        }
    }

    /// `trigger_use_targets_ex`: with a `delay`, the use waits that long
    /// (a `DelayedUse` entity); else it happens now.
    fn use_targets_after(&mut self, target: &str, delay: f32) {
        if delay != 0.0 {
            self.delayed.push((self.time + delay, target.to_string()));
        } else {
            self.use_targets(target);
        }
    }

    /// `trigger_use_targets` for the movers named `target`.
    fn use_targets(&mut self, target: &str) {
        if !target.is_empty() {
            self.used.push(target.to_string());
        }
        let named: Vec<usize> =
            (0..self.movers.len()).filter(|&i| self.movers[i].targetname.as_deref() == Some(target)).collect();
        for i in named {
            match self.movers[i].kind {
                Kind::Door { .. } => self.fire_door(i),
                Kind::Button { .. } => self.fire_button(i),
                // `func_plat_use` and `func_plat_trigger_use`: go down.
                Kind::Plat { .. } if matches!(self.movers[i].state, State::Top | State::Up) => self.run(i, Step::PlatGoDown),
                _ => {}
            }
        }
    }

    /// `func_door_fire` for the group of door `i`.
    fn fire_door(&mut self, i: usize) {
        let Kind::Door { group, toggle, .. } = self.movers[i].kind else { return };
        let members: Vec<usize> =
            (0..self.movers.len()).filter(|&j| matches!(self.movers[j].kind, Kind::Door { group: g, .. } if g == group)).collect();
        let close = toggle && matches!(self.movers[i].state, State::Up | State::Top);
        for j in members {
            if close {
                self.run(j, Step::DoorClose);
                continue;
            }
            // `func_door_go_up`.
            let Kind::Door { rotating, pos2, speed, wait, .. } = self.movers[j].kind else { continue };
            match self.movers[j].state {
                State::Up => {}
                State::Top => {
                    if wait > 0.0 || rotating {
                        let m = &mut self.movers[j];
                        if let Some((_, step)) = m.timer {
                            m.timer = Some((self.time + wait, step));
                        }
                    }
                }
                _ => {
                    let m = &mut self.movers[j];
                    m.state = State::Up;
                    let (o, a) = if rotating { (m.origin, pos2) } else { (pos2, m.angles) };
                    m.calc_move(o, a, speed, Step::DoorTop);
                    self.sound(j, false);
                }
            }
        }
    }

    /// `func_button_fire`.
    fn fire_button(&mut self, i: usize) {
        let Kind::Button { pos2, speed, wait, .. } = self.movers[i].kind else { return };
        let m = &mut self.movers[i];
        match m.state {
            State::Up => {}
            State::Top => {
                if wait > 0.0 {
                    m.timer = Some((self.time + wait, Step::ButtonReturn));
                }
            }
            _ => {
                m.state = State::Up;
                let angles = m.angles;
                m.calc_move(pos2, angles, speed, Step::ButtonTop);
                self.sound(i, false);
            }
        }
    }

    /// The end of a move or a timer.
    fn run(&mut self, i: usize, step: Step) {
        // `func_door_hit_top` and `_hit_bottom`, `func_plat_hit_top` and
        // `_hit_bottom`: the stop sound; `func_door_go_down`,
        // `func_plat_go_up` and `_go_down`: the move sound.
        match step {
            Step::DoorTop | Step::DoorBottom | Step::PlatTop | Step::PlatBottom => self.sound(i, true),
            Step::DoorClose | Step::PlatGoUp | Step::PlatGoDown => self.sound(i, false),
            Step::ButtonTop | Step::ButtonReturn | Step::ButtonBottom => {}
        }
        let now = self.time;
        let kind = self.movers[i].kind.clone();
        let m = &mut self.movers[i];
        let angles = m.angles;
        match (step, kind) {
            (Step::DoorTop, Kind::Door { wait, toggle, .. }) => {
                m.state = State::Top;
                if !toggle && wait >= 0.0 {
                    m.timer = Some((now + wait, Step::DoorClose));
                }
            }
            (Step::DoorClose, Kind::Door { rotating, pos1, speed, .. }) => {
                m.state = State::Down;
                let (o, a) = if rotating { (m.origin, pos1) } else { (pos1, angles) };
                m.calc_move(o, a, speed, Step::DoorBottom);
            }
            (Step::DoorBottom, _) => m.state = State::Bottom,
            (Step::PlatGoUp, Kind::Plat { pos1, speed, .. }) => {
                m.state = State::Up;
                m.calc_move(pos1, angles, speed, Step::PlatTop);
            }
            (Step::PlatTop, _) => {
                m.state = State::Top;
                m.timer = Some((now + 3.0, Step::PlatGoDown));
            }
            (Step::PlatGoDown, Kind::Plat { pos2, speed, .. }) => {
                m.state = State::Down;
                m.calc_move(pos2, angles, speed, Step::PlatBottom);
            }
            (Step::PlatBottom, _) => m.state = State::Bottom,
            (Step::ButtonTop, Kind::Button { wait, target, delay, .. }) => {
                m.state = State::Top;
                if wait >= 0.0 {
                    m.timer = Some((now + wait, Step::ButtonReturn));
                }
                self.use_targets_after(&target, delay);
            }
            (Step::ButtonReturn, Kind::Button { pos1, speed, .. }) => {
                m.state = State::Down;
                m.calc_move(pos1, angles, speed, Step::ButtonBottom);
            }
            (Step::ButtonBottom, _) => m.state = State::Bottom,
            _ => {}
        }
    }

    /// A mover that could not push the player (`blocked`); returns the
    /// damage it deals.
    fn blocked(&mut self, i: usize) -> f32 {
        match self.movers[i].kind {
            // `func_door_blocked`: a door with `dmg` hurts and keeps
            // pushing; a harmless one reverses unless it is a toggle or
            // never returns.
            Kind::Door { wait, toggle, dmg, .. } => {
                if dmg == 0.0 && wait >= 0.0 && !toggle {
                    if self.movers[i].state == State::Down {
                        self.fire_door_one(i);
                    } else {
                        self.run(i, Step::DoorClose);
                    }
                }
                dmg
            }
            // `func_plat_crush`: a killing plat only kills; others bite
            // with `dmg` and reverse.
            Kind::Plat { dmg, kills, .. } => {
                if !kills {
                    match self.movers[i].state {
                        State::Up => self.run(i, Step::PlatGoDown),
                        State::Down => self.run(i, Step::PlatGoUp),
                        _ => {}
                    }
                }
                dmg
            }
            _ => 0.0,
        }
    }

    fn fire_door_one(&mut self, i: usize) {
        let Kind::Door { rotating, pos2, speed, .. } = self.movers[i].kind else { return };
        let m = &mut self.movers[i];
        m.state = State::Up;
        let (o, a) = if rotating { (m.origin, pos2) } else { (pos2, m.angles) };
        m.calc_move(o, a, speed, Step::DoorTop);
        self.sound(i, false);
    }
}

/// The sounds of a mover entity: (start, stop, ambient).
///
/// - Doors: `sounds > 0` gives `plats/medplat1.wav` to start and
///   `plats/medplat2.wav` to stop, over the `noise2` and `noise1` keys.
/// - `func_plat`: `sounds` 0 means 2; 1 gives `plats/plat1.wav` and
///   `plat2.wav`, 2 and more `medplat1` and `medplat2`; the `sound1` and
///   `sound2` keys win; a negative `sounds` keeps `noise` and `noise1`.
/// - `func_button`: `noise`, or `misc/menu1.wav` when `sounds > 0`.
/// - `func_rotating`, `func_bobbing`: `noise` plays from the start.
fn noises(e: &Entity) -> (Option<String>, Option<String>, Option<String>) {
    let key = |k: &str| e.get(k).filter(|s| !s.is_empty()).map(str::to_string);
    let sounds = e.float("sounds").unwrap_or(0.0);
    let med = || (Some("plats/medplat1.wav".to_string()), Some("plats/medplat2.wav".to_string()));
    match e.classname() {
        "func_door" | "func_door_rotating" => {
            let (start, stop) = if sounds > 0.0 { med() } else { (key("noise2"), key("noise1")) };
            (start, stop, None)
        }
        "func_plat" => {
            let sounds = if sounds == 0.0 { 2.0 } else { sounds };
            let (mut start, mut stop) = if sounds >= 2.0 {
                med()
            } else if sounds == 1.0 {
                (Some("plats/plat1.wav".to_string()), Some("plats/plat2.wav".to_string()))
            } else {
                (key("noise"), key("noise1"))
            };
            start = key("sound1").or(start);
            stop = key("sound2").or(stop);
            (start, stop, None)
        }
        "func_button" => (key("noise").or_else(|| (sounds > 0.0).then(|| "misc/menu1.wav".to_string())), None, None),
        "func_rotating" | "func_bobbing" => (None, None, key("noise")),
        _ => (None, None, None),
    }
}

/// `func_doors_link`: doors of the same class whose boxes touch open
/// together. Returns the touch fields of groups that are not targeted.
fn link_doors(movers: &mut [Mover]) -> Vec<(Vec3, Vec3, usize)> {
    // Boxes of the closed doors, before any rotation, as at spawn.
    let closed = |m: &Mover| (m.origin + m.local_mins, m.origin + m.local_maxs);
    let n = movers.len();
    let mut group: Vec<usize> = (0..n).collect();
    fn root(group: &mut [usize], mut i: usize) -> usize {
        while group[i] != i {
            group[i] = group[group[i]];
            i = group[i];
        }
        i
    }
    let doors: Vec<usize> = (0..n).filter(|&i| matches!(movers[i].kind, Kind::Door { .. })).collect();
    let rotating = |m: &Mover| matches!(m.kind, Kind::Door { rotating: true, .. });
    let links = |m: &Mover| matches!(m.kind, Kind::Door { link: true, .. });
    for (a, &i) in doors.iter().enumerate() {
        for &j in &doors[a + 1..] {
            let (mi, mj) = (&movers[i], &movers[j]);
            let (ilo, ihi) = closed(mi);
            let (jlo, jhi) = closed(mj);
            let names_agree = match (&mi.targetname, &mj.targetname) {
                (Some(x), Some(y)) => x == y,
                _ => true,
            };
            if links(mi) && links(mj) && rotating(mi) == rotating(mj) && names_agree && ilo.cmple(jhi).all() && jlo.cmple(ihi).all() {
                let (ri, rj) = (root(&mut group, i), root(&mut group, j));
                group[rj] = ri;
            }
        }
    }
    let mut fields = Vec::new();
    for &i in &doors {
        let r = root(&mut group, i);
        if let Kind::Door { group: g, .. } = &mut movers[i].kind {
            *g = r;
        }
    }
    for &i in &doors {
        if root(&mut group, i) != i {
            continue;
        }
        let members: Vec<usize> = doors.iter().copied().filter(|&j| root(&mut group, j) == i).collect();
        if members.iter().any(|&j| movers[j].targetname.is_some()) {
            continue;
        }
        let (mut lo, mut hi) = closed(&movers[i]);
        for &j in &members {
            let (a, b) = closed(&movers[j]);
            lo = lo.min(a);
            hi = hi.max(b);
        }
        fields.push((lo - DOOR_FIELD, hi + DOOR_FIELD, i));
    }
    fields
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn brush_angles_follow_quake_conventions() {
        // Yaw turns +X toward +Y; positive pitch tilts +X down.
        assert!((rotation(Vec3::new(0.0, 90.0, 0.0)) * Vec3::X).distance(Vec3::Y) < 1e-6);
        assert!((rotation(Vec3::new(90.0, 0.0, 0.0)) * Vec3::X).distance(-Vec3::Z) < 1e-6);
        assert!((forward(Vec3::new(0.0, 180.0, 0.0))).distance(-Vec3::X) < 1e-6);
    }

    #[test]
    fn movers_take_their_sounds_from_sounds_noise_and_sound_keys() {
        let entity = |pairs: &[(&str, &str)]| Entity { fields: pairs.iter().map(|(k, v)| (k.to_string(), v.to_string())).collect() };
        let some = |s: &str| Some(s.to_string());
        let med = (some("plats/medplat1.wav"), some("plats/medplat2.wav"), None);
        // A plat sounds `medplat` by default, `plat` with `sounds 1`.
        assert_eq!(noises(&entity(&[("classname", "func_plat")])), med);
        assert_eq!(noises(&entity(&[("classname", "func_plat"), ("sounds", "1")])), (some("plats/plat1.wav"), some("plats/plat2.wav"), None));
        assert_eq!(noises(&entity(&[("classname", "func_plat"), ("sound1", "a.wav")])), (some("a.wav"), some("plats/medplat2.wav"), None));
        // A door is silent unless `sounds` or its `noise` keys say.
        assert_eq!(noises(&entity(&[("classname", "func_door")])), (None, None, None));
        assert_eq!(noises(&entity(&[("classname", "func_door"), ("noise1", "b.wav"), ("noise2", "c.wav")])), (some("c.wav"), some("b.wav"), None));
        assert_eq!(noises(&entity(&[("classname", "func_door_rotating"), ("sounds", "1"), ("noise1", "b.wav")])), med);
        assert_eq!(noises(&entity(&[("classname", "func_button"), ("sounds", "1")])), (some("misc/menu1.wav"), None, None));
        assert_eq!(noises(&entity(&[("classname", "func_rotating"), ("noise", "d.wav")])), (None, None, some("d.wav")));
    }
}

/// Real-map checks, run with `cargo test -p rexuiz-viewer -- --ignored`:
/// need the installed game data.
#[cfg(test)]
mod real_map {
    use super::*;
    use crate::player::{Env, Input, Params};
    use rexuiz_assets::{ShaderLibrary, Vfs};

    fn load(name: &str) -> Map {
        let mut vfs = Vfs::new();
        for dir in rexuiz_assets::default_game_dirs() {
            vfs.mount_game_dir(&dir).unwrap();
        }
        Map::load(&vfs, &ShaderLibrary::load(&vfs), name).unwrap()
    }

    /// Run the player (standing still) and the movers for `seconds`.
    fn run(map: &Map, movers: &mut Movers, player: &mut Player, seconds: f32) {
        let contents = |p: Vec3| map.collision.point_contents(p.into());
        for _ in 0..(seconds * 125.0) as usize {
            {
                let m = &*movers;
                let trace = |s: Vec3, e: Vec3, mins: Vec3, maxs: Vec3| m.trace(&map.collision, s, e, mins, maxs);
                let env = Env { trace: &trace, contents: &contents };
                player.frame(&Input::default(), 0.008, &Params::default(), &env);
            }
            movers.update(0.008, Some(player), &map.collision);
        }
    }

    #[test]
    #[ignore = "needs the Rexuiz game data"]
    fn walls_are_there_when_the_game_or_the_server_has_them() {
        let mut map = load("aggressor");
        // `*9`, across a passage: seven walls with `gametypefilter` `+race`,
        // not in the viewer's own deathmatch.
        let wall = map.bsp.models[9];
        let middle = (Vec3::from(wall.mins) + Vec3::from(wall.maxs)) / 2.0;
        let blocks = |map: &Map, movers: &Movers| movers.trace(&map.collision, middle, middle, Vec3::ZERO, Vec3::ZERO).start_solid;
        let movers = Movers::new(&map);
        assert_eq!(map.absent.len(), 7);
        assert!(!blocks(&map, &movers));
        // On a server, there while it is sent.
        map.leave_to_server();
        let mut movers = Movers::on_server(&map);
        let hidden = |movers: &Movers| movers.movers.iter().find(|m| m.model == 9).is_some_and(|m| !m.shown);
        assert!(hidden(&movers) && !blocks(&map, &movers));
        movers.follow([(9, Vec3::ZERO, Vec3::ZERO, true, true)].into_iter());
        assert!(!hidden(&movers) && blocks(&map, &movers));
        movers.follow(std::iter::empty());
        assert!(hidden(&movers) && !blocks(&map, &movers));
    }

    #[test]
    #[ignore = "needs the Rexuiz game data"]
    fn a_trigger_uses_its_target_after_its_delay() {
        // desertfactory's radio: a trigger_multiple with `delay 0.5` and
        // `wait 16` using the `radiomessage` speakers.
        let map = load("desertfactory");
        let mut movers = Movers::new(&map);
        let t = movers.triggers.iter().find(|t| t.target == "radiomessage").expect("no radio trigger");
        assert_eq!((t.delay, t.wait), (0.5, 16.0));
        let mut player = Player::new((t.mins + t.maxs) * 0.5);
        movers.update(0.008, Some(&mut player), &map.collision);
        assert!(movers.take_used().is_empty());
        let mut used = Vec::new();
        let mut waited = 0.0f32;
        while used.is_empty() && waited < 1.0 {
            movers.update(0.008, None, &map.collision);
            waited += 0.008;
            used = movers.take_used();
        }
        assert_eq!(used, ["radiomessage"]);
        assert!((waited - 0.5).abs() < 0.02, "{waited}");
    }

    #[test]
    #[ignore = "needs the Rexuiz game data"]
    fn lifts_carry_a_player_up_and_come_back_down() {
        for name in ["accident", "basementctf", "dieselpower", "strength"] {
            lifts_work(name);
        }
    }

    #[test]
    #[ignore = "needs a map named by LIFT_MAP"]
    fn any_maps_lifts_work() {
        // `LIFT_MAP`: a map to try, such as a new one.
        lifts_work(&std::env::var("LIFT_MAP").unwrap());
    }

    /// Ride every lift of map `name` up, step off, and see it come back.
    fn lifts_work(name: &str) {
        {
            let map = load(name);
            let mut movers = Movers::new(&map);
            let plats: Vec<usize> = (0..movers.movers.len())
                .filter(|&i| matches!(movers.movers[i].kind, Kind::Plat { field: Some(_), .. }))
                .filter(|&i| movers.movers[i].state == State::Bottom)
                .collect();
            assert!(!plats.is_empty(), "{name}: no lift");
            for i in plats {
                let Kind::Plat { pos1, pos2, speed, field: Some((lo, hi)), .. } = movers.movers[i].kind else { unreachable!() };
                let top_surface = movers.movers[i].origin.z + movers.movers[i].local_maxs.z;
                let mut player = Player::new(Vec3::new((lo.x + hi.x) / 2.0, (lo.y + hi.y) / 2.0, top_surface + 25.0));
                let fits = {
                    let m = &movers;
                    player.fits(&|s: Vec3, e: Vec3, mins: Vec3, maxs: Vec3| m.trace(&map.collision, s, e, mins, maxs))
                };
                if !fits {
                    println!("{name}: lift {i}: no room above its middle, skipped");
                    continue;
                }
                run(&map, &mut movers, &mut player, 0.5);
                assert_ne!(movers.movers[i].state, State::Bottom, "{name}: lift {i} did not start");
                // Carried: the player keeps its height above the lift.
                let above = player.origin.z - movers.movers[i].origin.z;
                let rise = pos1.z - pos2.z;
                run(&map, &mut movers, &mut player, rise / speed + 0.5);
                assert_eq!(movers.movers[i].origin.z, pos1.z, "{name}: lift {i} not at the top");
                let still_above = player.origin.z - movers.movers[i].origin.z;
                println!("{name}: lift {i} rose {rise:.0}, player {above:.1} -> {still_above:.1} above it");
                assert!((still_above - above).abs() < 1.0, "{name}: lift {i} lost the player");
                // Step off and wait: the lift goes back down.
                player.origin.z += 2000.0;
                run(&map, &mut movers, &mut player, 0.0);
                let mut idle = Player::new(Vec3::splat(1.0e5));
                run(&map, &mut movers, &mut idle, 4.0 + rise / speed);
                assert_eq!(movers.movers[i].state, State::Bottom, "{name}: lift {i} did not come back");
                // Up and down: start, stop, start, stop.
                let heard: Vec<String> = movers.take_sounds().into_iter().filter(|s| s.mover == i).map(|s| s.name).collect();
                let (start, stop) = (movers.movers[i].noise_move.clone().unwrap(), movers.movers[i].noise_stop.clone().unwrap());
                assert_eq!(heard, [start.clone(), stop.clone(), start, stop], "{name}: lift {i}");
            }
        }
    }

    #[test]
    #[ignore = "needs the Rexuiz game data"]
    fn doors_open_for_a_player_and_close_again() {
        for name in ["accident", "ruiner", "tutorial", "reslimed"] {
            let map = load(name);
            let mut movers = Movers::new(&map);
            let fields = movers.door_fields.clone();
            // Some maps only open doors from buttons and triggers.
            assert!(!fields.is_empty() || name != "accident", "{name}: no door fields");
            for (lo, hi, door) in fields {
                // Stand in the field next to the door, on the floor below it.
                let (dlo, dhi) = (movers.movers[door].origin + movers.movers[door].local_mins, movers.movers[door].origin + movers.movers[door].local_maxs);
                let mut spot = None;
                'search: for dx in [-1.0f32, 1.0] {
                    for axis in 0..2 {
                        let mut p = (dlo + dhi) / 2.0;
                        p[axis] = if dx < 0.0 { dlo[axis] - 40.0 } else { dhi[axis] + 40.0 };
                        p.z = dlo.z + 25.0;
                        let player = Player::new(p);
                        let trace = |s: Vec3, e: Vec3, mins: Vec3, maxs: Vec3| movers.trace(&map.collision, s, e, mins, maxs);
                        if p.cmpge(lo).all() && p.cmple(hi).all() && player.fits(&trace) {
                            spot = Some(p);
                            break 'search;
                        }
                    }
                }
                let Some(spot) = spot else {
                    println!("{name}: door {door}: no free spot next to it, skipped");
                    continue;
                };
                let mut player = Player::new(spot);
                movers.take_sounds();
                run(&map, &mut movers, &mut player, 0.1);
                assert_ne!(movers.movers[door].state, State::Bottom, "{name}: door {door} did not open");
                run(&map, &mut movers, &mut player, 3.0);
                let opened = (movers.movers[door].origin, movers.movers[door].angles);
                println!("{name}: door {door} opened to {opened:.0?}");
                let mut away = Player::new(Vec3::splat(1.0e5));
                run(&map, &mut movers, &mut away, 12.0);
                assert_eq!(movers.movers[door].state, State::Bottom, "{name}: door {door} did not close");
                let heard: Vec<String> = movers.take_sounds().into_iter().filter(|s| s.mover == door).map(|s| s.name).collect();
                let m = &movers.movers[door];
                let expected: Vec<String> = [&m.noise_move, &m.noise_stop, &m.noise_move, &m.noise_stop].into_iter().flatten().cloned().collect();
                println!("{name}: door {door} sounds {heard:?}");
                assert_eq!(heard, expected, "{name}: door {door}");
            }
        }
    }

    #[test]
    #[ignore = "needs the Rexuiz game data"]
    fn buttons_and_triggers_open_their_doors() {
        for name in ["ruiner", "warfare", "tutorial", "desertfactory"] {
            let map = load(name);
            let mut movers = Movers::new(&map);
            let buttons: Vec<usize> =
                (0..movers.movers.len()).filter(|&i| matches!(movers.movers[i].kind, Kind::Button { .. })).collect();
            for b in buttons {
                let Kind::Button { target, .. } = movers.movers[b].kind.clone() else { unreachable!() };
                let doors: Vec<usize> = (0..movers.movers.len())
                    .filter(|&i| movers.movers[i].targetname.as_deref() == Some(target.as_str()))
                    .collect();
                movers.fire_button(b);
                let mut away = Player::new(Vec3::splat(1.0e5));
                run(&map, &mut movers, &mut away, 2.0);
                let moved = doors.iter().filter(|&&d| movers.movers[d].state != State::Bottom).count();
                println!("{name}: button {b} -> {target}: {moved} of {} targets moved", doors.len());
            }
            for t in 0..movers.triggers.len() {
                let (lo, hi, target) = (movers.triggers[t].mins, movers.triggers[t].maxs, movers.triggers[t].target.clone());
                let mut player = Player::new((lo + hi) / 2.0);
                movers.touch(&player);
                let hit = movers.movers.iter().filter(|m| m.targetname.as_deref() == Some(target.as_str())).count();
                run(&map, &mut movers, &mut player, 0.0);
                println!("{name}: trigger {t} -> {target} ({hit} movers)");
            }
        }
    }
}
