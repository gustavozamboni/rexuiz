//! Gibs and shell casings: models the client throws about on its own,
//! ported from `client/gib.qc` and `client/casing.qc` with the default
//! client settings of `1vs1/cfg/client.in`.
//!
//! - `violence_gib_splash_at` (`server/violence.qc`) sends a splash of a
//!   type and an amount; `gib_read` turns it into blood (type 2), one
//!   chunk (type 3) or a whole body (type 1: `misc/gib.wav`, an eye, a
//!   skull, ten `bloodshower`s, two arms, two chests, two legs and four
//!   chunks for an amount of 1). The amount travels as sixteenths in a
//!   byte (1 to 255) and the origin in steps of 4 units (`* 4 + 2`).
//! - `casing_spawn` (`server/casing.qc`) throws a shotgun shell
//!   (`g_casings 2`: also the uzi's and the rifle's brass) from the
//!   weapon's `shell` tag; the client adds `2 * prandomvec()` to its speed
//!   and spins it at `'0 250 0' + 100 * prandomvec()` degrees a second.
//! - Each piece moves with `physics_move_toss` (`client/physics/move.qc`,
//!   `MOVETYPE_BOUNCE`): gravity, a bounce keeping half the speed into
//!   the surface, and a stop on a floor (normal z above 0.7) when the
//!   speed into it is under `60 / 800 * sv_gravity`. Only the world
//!   stops it (`SOLID_TRIGGER`, `MOVE_NOMONSTERS`).
//! - A chunk splats on its first impact (`gib_touch`: one of
//!   `misc/gib_splat01` to `04` and a `blood` puff) and goes; the other
//!   gibs stay until `cl_gibs_lifetime` (14 s, plus up to 15 %), the
//!   casings `cl_casings_shell_time` and `_bronze_time` (5 s). Each fades
//!   over its last second. A casing hitting a surface faster than 50
//!   units/s clinks (`weapons/casings1` to `3` for a shell,
//!   `weapons/brass1` to `3` otherwise), at most every 0.2 s. A sky
//!   (`Q3SURFACEFLAG_NOIMPACT`) takes any piece away at once.
//! - `cl_gibs_maxcount 100` and `cl_casings_maxcount 30`: past them the
//!   oldest goes.
//!
//! The client's `prandom()` and `prandomvec()` give numbers in `[0, 1)`
//! for each axis (shortened when longer than 1), so the pieces lean
//! towards positive x, y and z; that bias is kept. The speeds are not
//! compressed as the network would (`net_compress_vec`).
//!
//! Not ported: other species than humans (robot and alien gibs, their
//! blood), `cl_gentle` and `cl_particlegibs` (off by default).
//! `cl_nogibs` (0: all; the menu's 0.5, 0.75, 1: none) scales a splash's
//! amount down, and `cl_casings 0` (or a `cl_casings_maxcount` of 0)
//! throws no casings.

use glam::Vec3;
use rexuiz_assets::collision::{SURF_NOIMPACT, Trace};

/// Every sound the pieces and the hits play (`gib_precache`,
/// `casing_precache`, `player_precache`'s impacts), to load with the map.
pub const SOUNDS: &[&str] = &[
    "misc/gib.wav",
    "misc/gib_splat01.wav",
    "misc/gib_splat02.wav",
    "misc/gib_splat03.wav",
    "misc/gib_splat04.wav",
    "weapons/brass1.wav",
    "weapons/brass2.wav",
    "weapons/brass3.wav",
    "weapons/casings1.wav",
    "weapons/casings2.wav",
    "weapons/casings3.wav",
    "misc/armorimpact.wav",
    "misc/bodyimpact1.wav",
    "misc/bodyimpact2.wav",
];

/// `EFFECT_ALPHA_MIN_VISIBLE`: fainter pieces are removed.
const ALPHA_MIN_VISIBLE: f32 = 0.003;
/// `MAX_CLIP_PLANES`: surfaces met in one move.
const MAX_CLIP_PLANES: usize = 5;

/// The models thrown about, each with its file.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Model {
    Chunk,
    Eye,
    Skull,
    Arm,
    Chest,
    SmallChest,
    Leg1,
    Leg2,
    /// A shotgun shell (`casing_shell.mdl`).
    Shell,
    /// A bullet's brass (`casing_bronze.mdl`).
    Bronze,
}

impl Model {
    pub const ALL: [Model; 10] =
        [Model::Chunk, Model::Eye, Model::Skull, Model::Arm, Model::Chest, Model::SmallChest, Model::Leg1, Model::Leg2, Model::Shell, Model::Bronze];

    /// The model's file (`gib_precache`, `casing_precache`).
    pub fn path(self) -> &'static str {
        match self {
            Model::Chunk => "models/gibs/chunk.mdl",
            Model::Eye => "models/gibs/eye.md3",
            Model::Skull => "models/gibs/bloodyskull.md3",
            Model::Arm => "models/gibs/arm.md3",
            Model::Chest => "models/gibs/chest.md3",
            Model::SmallChest => "models/gibs/smallchest.md3",
            Model::Leg1 => "models/gibs/leg1.md3",
            Model::Leg2 => "models/gibs/leg2.md3",
            Model::Shell => "models/casing_shell.mdl",
            Model::Bronze => "models/casing_bronze.mdl",
        }
    }

    /// Copies the renderer keeps of the model: a body gives four chunks
    /// and two arms and legs, and heavy hits more chunks.
    pub fn pool(self) -> usize {
        match self {
            Model::Chunk => 48,
            Model::Shell | Model::Bronze => 30,
            Model::Arm | Model::Leg1 | Model::Leg2 => 24,
            _ => 16,
        }
    }

    fn is_casing(self) -> bool {
        matches!(self, Model::Shell | Model::Bronze)
    }
}

/// The settings, with their `cfg/client.in` defaults.
#[derive(Debug, Clone, Copy)]
pub struct Params {
    /// `cl_gibs_lifetime`, seconds.
    pub gib_lifetime: f32,
    /// `cl_gibs_maxcount`.
    pub gib_max: usize,
    /// `cl_casings_maxcount`.
    pub casing_max: usize,
    /// `cl_casings_shell_time`, `cl_casings_bronze_time`, seconds.
    pub shell_time: f32,
    pub bronze_time: f32,
    /// `cl_nogibs`, 0 to 1: the share of each splash left out.
    pub nogibs: f32,
    /// `cl_casings`.
    pub casings: bool,
}

impl Default for Params {
    fn default() -> Self {
        Self { gib_lifetime: 14.0, gib_max: 100, casing_max: 30, shell_time: 5.0, bronze_time: 5.0, nogibs: 0.0, casings: true }
    }
}

/// `violence_gib_splash_at`'s type.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Splash {
    /// 1: a body comes apart.
    Body,
    /// 2: blood from a hit.
    Blood,
    /// 3: a chunk from a heavy hit.
    Chunk,
}

/// Who a hit lands on, for [`Debris::wound`].
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Wound {
    /// A living player (`player_damage`): the armour's and the health's
    /// shares of the damage.
    Alive { save: f32, take: f32 },
    /// A corpse (`player_corpse_damage`): 5 points ignored, at least 1
    /// through.
    Corpse,
}

/// A spent case thrown by a shot (`casing_spawn`), as the server sends it.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Casing {
    /// A shotgun shell rather than brass.
    pub shell: bool,
    pub at: Vec3,
    pub velocity: Vec3,
    /// `vectoangles(v_forward)`, degrees (pitch up, yaw, roll).
    pub angles: Vec3,
}

/// A sound for the caller to play at a point (`ATTN_NORM`).
#[derive(Debug, Clone, PartialEq)]
pub struct Sound {
    pub name: String,
    pub at: Vec3,
}

/// A point effect for the caller to spawn.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Effect {
    pub name: &'static str,
    pub at: Vec3,
    pub velocity: Vec3,
    pub count: f32,
}

/// One piece in flight or at rest.
#[derive(Debug, Clone, Copy)]
pub struct Piece {
    pub model: Model,
    pub origin: Vec3,
    pub velocity: Vec3,
    /// Degrees: pitch, yaw, roll.
    pub angles: Vec3,
    avelocity: Vec3,
    mins: Vec3,
    maxs: Vec3,
    on_ground: bool,
    /// When it is gone (`nextthink` of a gib, `cnt` of a casing); it
    /// fades over the second before.
    end: f32,
    /// A casing's `nextthink`: no clink before then.
    quiet_until: f32,
}

/// What a trace through the world gives: `trace(start, end, mins, maxs)`.
pub type WorldTrace<'a> = dyn Fn(Vec3, Vec3, Vec3, Vec3) -> Trace + 'a;

/// The pieces, their clock and what they ask to play.
pub struct Debris {
    pub params: Params,
    pieces: Vec<Piece>,
    time: f32,
    seed: u32,
    sounds: Vec<Sound>,
    effects: Vec<Effect>,
}

impl Debris {
    pub fn new(params: Params) -> Self {
        Self { params, pieces: Vec::new(), time: 0.0, seed: 0x2545_f491, sounds: Vec::new(), effects: Vec::new() }
    }

    /// The pieces, oldest first, with how opaque each is (0 to 1).
    pub fn pieces(&self) -> impl Iterator<Item = (&Piece, f32)> + '_ {
        self.pieces.iter().map(|p| (p, self.alpha(p)))
    }

    fn alpha(&self, p: &Piece) -> f32 {
        (p.end - self.time).clamp(0.0, 1.0)
    }

    /// The sounds asked for since the last call.
    pub fn take_sounds(&mut self) -> Vec<Sound> {
        std::mem::take(&mut self.sounds)
    }

    /// The effects asked for since the last call.
    pub fn take_effects(&mut self) -> Vec<Effect> {
        std::mem::take(&mut self.effects)
    }

    /// `prandom()`: `[0, 1)`.
    fn prandom(&mut self) -> f32 {
        self.seed ^= self.seed << 13;
        self.seed ^= self.seed >> 17;
        self.seed ^= self.seed << 5;
        (self.seed >> 8) as f32 / (1u32 << 24) as f32
    }

    /// `prandomvec()`: each axis in `[0, 1)`, times 0.57735 when the
    /// vector is longer than 1.
    fn prandomvec(&mut self) -> Vec3 {
        let v = Vec3::new(self.prandom(), self.prandom(), self.prandom());
        if v.length() > 1.0 { v * 0.57735 } else { v }
    }

    /// `randomvec()`: a point in the unit ball.
    fn randomvec(&mut self) -> Vec3 {
        loop {
            let v = Vec3::new(self.prandom(), self.prandom(), self.prandom()) * 2.0 - Vec3::ONE;
            if v.length_squared() <= 1.0 {
                return v;
            }
        }
    }

    /// `violence_gib_splash_at` then `gib_read`: a splash of `kind` at
    /// `org`, carried along `vel`, `amount` strong (1 for a whole body,
    /// a hit's damage / 16 for blood).
    pub fn splash(&mut self, kind: Splash, org: Vec3, vel: Vec3, amount: f32) {
        // The byte of sixteenths and the coordinates in steps of 4.
        let amount = (amount * 16.0).clamp(1.0, 255.0).floor() / 16.0 * (1.0 - self.params.nogibs);
        if amount <= 0.0 {
            return;
        }
        let org = (org / 4.0).floor() * 4.0 + Vec3::splat(2.0);
        match kind {
            Splash::Body => {
                self.sounds.push(Sound { name: "misc/gib.wav".into(), at: org });
                if self.prandom() < amount {
                    let spread = self.prandomvec() * 150.0;
                    self.toss(Model::Eye, org, vel, spread);
                }
                for _ in 0..10 {
                    let v = self.randomvec() * 1200.0;
                    self.effects.push(Effect { name: "bloodshower", at: org, velocity: v, count: amount });
                }
                if self.prandom() < amount {
                    let at = org + 16.0 * self.prandomvec();
                    let spread = self.prandomvec() * 100.0;
                    self.toss(Model::Skull, at, vel, spread);
                }
                let mut c = 0.0;
                while c < amount {
                    let chance = amount - c;
                    for (model, lift, speed) in [
                        (Model::Arm, 8.0, 90.0),
                        (Model::Arm, 8.0, 90.0),
                        (Model::Chest, 0.0, 80.0),
                        (Model::SmallChest, 0.0, 80.0),
                        (Model::Leg1, -5.0, 85.0),
                        (Model::Leg2, -5.0, 85.0),
                    ] {
                        if self.prandom() < chance {
                            let at = org + 16.0 * self.prandomvec() + Vec3::Z * lift;
                            let spread = self.prandomvec() * (self.prandom() * 120.0 + speed);
                            self.toss(model, at, vel, spread);
                        }
                    }
                    // These splat on impact.
                    for _ in 0..4 {
                        if self.prandom() < chance {
                            let at = org + 16.0 * self.prandomvec();
                            let spread = self.prandomvec() * 450.0;
                            self.toss(Model::Chunk, at, vel, spread);
                        }
                    }
                    c += 1.0;
                }
            }
            Splash::Blood => self.effects.push(Effect { name: "blood", at: org, velocity: vel, count: amount * 16.0 }),
            Splash::Chunk => {
                if self.prandom() < amount {
                    let spread = self.prandomvec() * (self.prandom() * 30.0 + 20.0);
                    self.toss(Model::Chunk, org, vel, spread);
                }
            }
        }
    }

    /// The splashes of a hit of `damage` at `at` pushing by `force`:
    /// blood for up to 200 of it, then one chunk thrown back past 50 of
    /// what hurts and another past 100. Returns the impact sound to play
    /// on the player's `CHAN_PROJECTILE`: `misc/armorimpact` when the
    /// armour took more than 10, else `misc/bodyimpact2` over 30 of what
    /// hurts and `bodyimpact1` over 10.
    pub fn wound(&mut self, at: Vec3, force: Vec3, damage: f32, wound: Wound) -> Option<&'static str> {
        self.splash(Splash::Blood, at, force, damage.clamp(0.0, 200.0) / 16.0);
        let (save, hurt) = match wound {
            Wound::Alive { save, take } => (save, take),
            Wound::Corpse => (0.0, (damage - 5.0).max(1.0)),
        };
        let sound = if save > 10.0 {
            Some("misc/armorimpact.wav")
        } else if hurt > 30.0 {
            Some("misc/bodyimpact2.wav")
        } else if hurt > 10.0 {
            Some("misc/bodyimpact1.wav")
        } else {
            None
        };
        if hurt > 50.0 {
            self.splash(Splash::Chunk, at, force * -0.1, 1.0);
        }
        if hurt > 100.0 {
            self.splash(Splash::Chunk, at, force * -0.2, 1.0);
        }
        sound
    }

    /// `gib_toss` with `cl_gibs_velocity_scale 1`, `_random 1` and
    /// `_up 0`: a 16-unit box spinning as fast as it flies.
    fn toss(&mut self, model: Model, org: Vec3, vconst: Vec3, vrand: Vec3) {
        let velocity = vconst + vrand;
        let avelocity = self.prandomvec() * velocity.length();
        let end = self.time + self.params.gib_lifetime * (1.0 + self.prandom() * 0.15);
        self.pieces.push(Piece {
            model,
            origin: org,
            velocity,
            angles: Vec3::ZERO,
            avelocity,
            mins: Vec3::splat(-8.0),
            maxs: Vec3::splat(8.0),
            on_ground: false,
            end,
            quiet_until: 0.0,
        });
        self.cap(false);
    }

    /// `casing_read`.
    pub fn casing(&mut self, c: &Casing) {
        if !self.params.casings || self.params.casing_max == 0 {
            return;
        }
        let velocity = c.velocity + 2.0 * self.prandomvec();
        let avelocity = Vec3::new(0.0, 250.0, 0.0) + 100.0 * self.prandomvec();
        // The angles travel as bytes of 360/256 degrees.
        let angles = (c.angles * 256.0 / 360.0).floor().rem_euclid(Vec3::splat(256.0)) * 360.0 / 256.0;
        let (model, life) = if c.shell { (Model::Shell, self.params.shell_time) } else { (Model::Bronze, self.params.bronze_time) };
        self.pieces.push(Piece {
            model,
            origin: c.at,
            velocity,
            angles,
            avelocity,
            mins: Vec3::new(0.0, 0.0, -1.0),
            maxs: Vec3::new(0.0, 0.0, -1.0),
            on_ground: false,
            end: self.time + life,
            quiet_until: 0.0,
        });
        self.cap(true);
    }

    /// Remove the oldest gib or casing past its maximum.
    fn cap(&mut self, casings: bool) {
        let max = if casings { self.params.casing_max } else { self.params.gib_max };
        if self.pieces.iter().filter(|p| p.model.is_casing() == casings).count() > max
            && let Some(i) = self.pieces.iter().position(|p| p.model.is_casing() == casings)
        {
            self.pieces.remove(i);
        }
    }

    /// `gib_draw` and `casing_draw` for a frame of `dt` seconds: each
    /// piece moves (a resting casing lies flat and is tossed again),
    /// then the faded ones go.
    pub fn update(&mut self, dt: f32, gravity: f32, trace: &WorldTrace) {
        self.time += dt;
        let mut pieces = std::mem::take(&mut self.pieces);
        for p in &mut pieces {
            if p.model.is_casing() && p.on_ground {
                p.angles.x = 0.0;
                p.angles.z = 0.0;
                p.on_ground = false;
            }
            self.toss_move(p, dt, gravity, trace);
        }
        pieces.retain(|p| self.alpha(p) >= ALPHA_MIN_VISIBLE);
        self.pieces = pieces;
    }

    /// `physics_move_toss` with `MOVETYPE_BOUNCE`, `bouncefactor 0.5` and
    /// `bouncestop 60 / 800`.
    fn toss_move(&mut self, p: &mut Piece, dt: f32, gravity: f32, trace: &WorldTrace) {
        if p.on_ground {
            if p.velocity.z >= 1.0 / 32.0 {
                p.on_ground = false;
            } else {
                // On the world (`groundentity` is world): it stays.
                return;
            }
        }
        p.velocity.z -= dt * gravity;
        p.angles += p.avelocity * dt;
        let mut movetime = dt;
        for _ in 0..MAX_CLIP_PLANES {
            if movetime <= 0.0 {
                break;
            }
            let push = p.velocity * movetime;
            let mut t = trace(p.origin, p.origin + push, p.mins, p.maxs);
            if t.start_solid {
                unstick(p, trace);
                t = trace(p.origin, p.origin + push, p.mins, p.maxs);
            }
            p.origin = Vec3::from(t.end);
            if t.fraction < 1.0 {
                self.touch(p, &t);
            }
            if t.fraction >= 1.0 {
                break;
            }
            movetime *= 1.0 - t.fraction.min(1.0);
            let normal = Vec3::from(t.normal);
            p.velocity = clip_velocity(p.velocity, normal, 1.5);
            let stop = 60.0 / 800.0 * gravity;
            let d = normal.dot(p.velocity);
            if normal.z > 0.7 && d < stop && d > -stop {
                p.on_ground = true;
                p.velocity = Vec3::ZERO;
                p.avelocity = Vec3::ZERO;
                break;
            }
            p.on_ground = false;
        }
    }

    /// `gib_touch`, `gib_remove_on_noimpact` and `casing_touch`, with the
    /// speed before the bounce.
    fn touch(&mut self, p: &mut Piece, t: &Trace) {
        if t.surface_flags & SURF_NOIMPACT != 0 {
            p.end = self.time;
            return;
        }
        match p.model {
            Model::Chunk => {
                let n = (self.prandom() * 4.0 + 1.0).floor();
                self.sounds.push(Sound { name: format!("misc/gib_splat0{n}.wav"), at: p.origin });
                self.effects.push(Effect { name: "blood", at: p.origin + Vec3::Z, velocity: Vec3::new(0.0, 0.0, 30.0), count: 10.0 });
                p.end = self.time;
            }
            Model::Shell | Model::Bronze => {
                if p.velocity.length() > 50.0 && self.time >= p.quiet_until {
                    let n = (self.prandom() * 3.0).floor() + 1.0;
                    let name = if p.model == Model::Shell { format!("weapons/casings{n}.wav") } else { format!("weapons/brass{n}.wav") };
                    self.sounds.push(Sound { name, at: p.origin });
                }
                p.quiet_until = self.time + 0.2;
            }
            _ => {}
        }
    }
}

/// `physics_move_clip_velocity`: the speed into the surface taken off
/// `f` times, tiny axes zeroed.
fn clip_velocity(v: Vec3, normal: Vec3, f: f32) -> Vec3 {
    let v = v - normal * v.dot(normal) * f;
    Vec3::new(snap(v.x), snap(v.y), snap(v.z))
}

fn snap(x: f32) -> f32 {
    if x > -0.1 && x < 0.1 { 0.0 } else { x }
}

/// `physics_move_unstick_entity`: the first nearby spot out of the walls,
/// a unit to a side or corner, then up to 17 down or up.
fn unstick(p: &mut Piece, trace: &WorldTrace) {
    let mut offsets = vec![
        Vec3::ZERO,
        Vec3::NEG_X,
        Vec3::X,
        Vec3::NEG_Y,
        Vec3::Y,
        Vec3::new(-1.0, -1.0, 0.0),
        Vec3::new(1.0, -1.0, 0.0),
        Vec3::new(-1.0, 1.0, 0.0),
        Vec3::new(1.0, 1.0, 0.0),
    ];
    for i in 1..=17 {
        offsets.push(Vec3::Z * -(i as f32));
        offsets.push(Vec3::Z * i as f32);
    }
    for ofs in offsets {
        let at = p.origin + ofs;
        if !trace(at, at, p.mins, p.maxs).start_solid {
            p.origin = at;
            return;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn trace_result(fraction: f32, end: Vec3, normal: Vec3, flags: i32) -> Trace {
        Trace { fraction, end: end.into(), normal: normal.into(), start_solid: false, all_solid: false, surface_flags: flags, contents: 0 }
    }

    /// A floor at z = 0 (its surface flags given), for a box going down.
    fn floor(flags: i32) -> impl Fn(Vec3, Vec3, Vec3, Vec3) -> Trace {
        move |s: Vec3, e: Vec3, mins: Vec3, _: Vec3| {
            let low = |p: Vec3| p.z + mins.z;
            if low(e) >= 0.0 || low(s) < 0.0 {
                return trace_result(1.0, e, Vec3::ZERO, 0);
            }
            let f = low(s) / (low(s) - low(e));
            trace_result(f, s + (e - s) * f, Vec3::Z, flags)
        }
    }

    #[test]
    fn a_body_comes_apart_into_twelve_pieces_with_a_sound_and_blood() {
        let mut d = Debris::new(Params::default());
        d.splash(Splash::Body, Vec3::new(1.0, 2.0, 100.0), Vec3::ZERO, 1.0);
        let models: Vec<Model> = d.pieces().map(|(p, _)| p.model).collect();
        assert_eq!(models.len(), 12, "{models:?}");
        assert_eq!(models.iter().filter(|m| **m == Model::Chunk).count(), 4);
        assert_eq!(models.iter().filter(|m| **m == Model::Arm).count(), 2);
        let sounds = d.take_sounds();
        // The origin is sent in steps of 4 units.
        assert_eq!(sounds, [Sound { name: "misc/gib.wav".into(), at: Vec3::new(2.0, 2.0, 102.0) }]);
        let effects = d.take_effects();
        assert_eq!(effects.len(), 10);
        assert!(effects.iter().all(|e| e.name == "bloodshower" && e.count == 1.0 && e.velocity.length() <= 1200.0));
    }

    #[test]
    fn blood_counts_the_damage_and_a_heavy_hit_throws_a_chunk() {
        let mut d = Debris::new(Params::default());
        // 30 damage: 30 / 16, sent as 30 sixteenths.
        d.splash(Splash::Blood, Vec3::ZERO, Vec3::X, 30.0 / 16.0);
        assert_eq!(d.take_effects()[0].count, 30.0);
        // Too little rounds up to a sixteenth.
        d.splash(Splash::Blood, Vec3::ZERO, Vec3::X, 0.0);
        assert_eq!(d.take_effects()[0].count, 1.0);
        d.splash(Splash::Chunk, Vec3::ZERO, Vec3::X, 1.0);
        assert_eq!(d.pieces().count(), 1);
    }

    #[test]
    fn a_wound_bleeds_and_sounds_by_what_hurts() {
        let mut d = Debris::new(Params::default());
        assert_eq!(d.wound(Vec3::ZERO, Vec3::X, 20.0, Wound::Alive { save: 12.0, take: 8.0 }), Some("misc/armorimpact.wav"));
        assert_eq!(d.take_effects()[0].count, 20.0);
        assert_eq!(d.wound(Vec3::ZERO, Vec3::X, 120.0, Wound::Alive { save: 0.0, take: 120.0 }), Some("misc/bodyimpact2.wav"));
        assert_eq!(d.pieces().count(), 2);
        // A corpse ignores 5: 15 is 10, no sound.
        assert_eq!(d.wound(Vec3::ZERO, Vec3::X, 15.0, Wound::Corpse), None);
        assert_eq!(d.wound(Vec3::ZERO, Vec3::X, 16.0, Wound::Corpse), Some("misc/bodyimpact1.wav"));
        // The blood stops at 200.
        d.take_effects();
        d.wound(Vec3::ZERO, Vec3::X, 500.0, Wound::Corpse);
        assert_eq!(d.take_effects()[0].count, 200.0);
    }

    #[test]
    fn a_chunk_splats_on_the_floor_and_goes() {
        let mut d = Debris::new(Params::default());
        d.splash(Splash::Chunk, Vec3::new(0.0, 0.0, 30.0), Vec3::new(0.0, 0.0, -500.0), 1.0);
        let world = floor(0);
        for _ in 0..20 {
            d.update(0.01, 800.0, &world);
        }
        assert_eq!(d.pieces().count(), 0);
        let sounds = d.take_sounds();
        assert_eq!(sounds.len(), 1);
        assert!(sounds[0].name.starts_with("misc/gib_splat0"), "{sounds:?}");
        assert_eq!(d.take_effects()[0].name, "blood");
    }

    #[test]
    fn a_gib_bounces_settles_and_fades_after_its_lifetime() {
        let mut d = Debris::new(Params::default());
        d.toss(Model::Arm, Vec3::new(0.0, 0.0, 50.0), Vec3::new(0.0, 0.0, -400.0), Vec3::ZERO);
        let world = floor(0);
        let mut highest_after_bounce = 0.0f32;
        let mut bounced = false;
        for _ in 0..300 {
            d.update(0.01, 800.0, &world);
            let p = d.pieces().next().unwrap().0;
            bounced |= p.velocity.z > 0.0;
            if bounced {
                highest_after_bounce = highest_after_bounce.max(p.origin.z);
            }
        }
        // Landing at about 476 units/s, it comes back up at half that:
        // about 35 units over its resting height of 8.
        assert!(bounced && highest_after_bounce > 38.0 && highest_after_bounce < 48.0, "{highest_after_bounce}");
        let (p, alpha) = d.pieces().next().unwrap();
        assert!(p.on_ground && p.velocity == Vec3::ZERO && (p.origin.z - 8.0).abs() < 1e-3, "{p:?}");
        assert_eq!(alpha, 1.0);
        // 14 to 16.1 s.
        for _ in 0..1400 {
            d.update(0.01, 800.0, &world);
        }
        assert_eq!(d.pieces().count(), 0);
    }

    #[test]
    fn the_sky_takes_a_gib_away() {
        let mut d = Debris::new(Params::default());
        d.toss(Model::Leg1, Vec3::new(0.0, 0.0, 50.0), Vec3::new(0.0, 0.0, -400.0), Vec3::ZERO);
        let world = floor(SURF_NOIMPACT);
        for _ in 0..30 {
            d.update(0.01, 800.0, &world);
        }
        assert_eq!(d.pieces().count(), 0);
        assert!(d.take_sounds().is_empty());
    }

    #[test]
    fn a_casing_clinks_when_it_lands_fast_and_lies_flat() {
        let mut d = Debris::new(Params::default());
        let c = Casing { shell: true, at: Vec3::new(0.0, 0.0, 40.0), velocity: Vec3::new(0.0, 0.0, -300.0), angles: Vec3::new(30.0, -90.0, 0.0) };
        d.casing(&c);
        // -90 degrees comes back as 270.
        assert_eq!(d.pieces().next().unwrap().0.angles.y, 270.0);
        let world = floor(0);
        for _ in 0..200 {
            d.update(0.01, 800.0, &world);
        }
        let sounds = d.take_sounds();
        assert!(!sounds.is_empty() && sounds.iter().all(|s| s.name.starts_with("weapons/casings")), "{sounds:?}");
        let p = d.pieces().next().unwrap().0;
        assert_eq!((p.angles.x, p.angles.z), (0.0, 0.0));
        // Gone after 5 s.
        for _ in 0..400 {
            d.update(0.01, 800.0, &world);
        }
        assert_eq!(d.pieces().count(), 0);
    }

    #[test]
    fn past_the_maximum_the_oldest_casing_goes() {
        let mut d = Debris::new(Params { casing_max: 2, ..Params::default() });
        for x in [1.0, 2.0, 3.0] {
            d.casing(&Casing { shell: false, at: Vec3::X * x, velocity: Vec3::ZERO, angles: Vec3::ZERO });
        }
        d.splash(Splash::Chunk, Vec3::ZERO, Vec3::ZERO, 1.0);
        let casings: Vec<f32> = d.pieces().filter(|(p, _)| p.model == Model::Bronze).map(|(p, _)| p.origin.x).collect();
        assert_eq!(casings, [2.0, 3.0]);
        assert_eq!(d.pieces().count(), 3);
    }

    #[test]
    fn nogibs_and_casings_off_leave_less() {
        // `cl_nogibs 1`: nothing; 0.5: half the blood.
        let mut d = Debris::new(Params { nogibs: 1.0, ..Params::default() });
        d.splash(Splash::Body, Vec3::ZERO, Vec3::ZERO, 1.0);
        assert_eq!(d.pieces().count(), 0);
        assert!(d.take_sounds().is_empty());
        let mut d = Debris::new(Params { nogibs: 0.5, ..Params::default() });
        d.splash(Splash::Blood, Vec3::ZERO, Vec3::X, 30.0 / 16.0);
        assert_eq!(d.take_effects()[0].count, 15.0);
        let mut d = Debris::new(Params { casings: false, ..Params::default() });
        d.casing(&Casing { shell: true, at: Vec3::ZERO, velocity: Vec3::ZERO, angles: Vec3::ZERO });
        assert_eq!(d.pieces().count(), 0);
    }
}
