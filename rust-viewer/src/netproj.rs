//! The projectiles a server sends as client QuakeC entities
//! (`NET_CSQC_PROJECTILE`), moved and drawn as Rexuiz's client does
//! (`client/projectile.qc`): each type has its model, scale, trail and
//! flight sound (`projectile_read`); an "interpolated" projectile slides
//! from its last place to the new one over a server tick
//! (`client/interpolate.qc`), a "client-side" one (flag 128) flies by
//! itself between updates, tossed or bouncing under gravity
//! (`physics_move_match_server`, `client/physics/move.qc`).
//!
//! The models are drawn by the viewer's shot pools ([`crate::shots`]).
//! Not ported: the nadgets' projectiles (`PROJECTILE_HG_*`) and the
//! laser bolts of the RM mode, which have no pool; plain and glowing
//! bullets, drawn as their trail only; the projectiles' collision sizes
//! (`projectile_info_read`, traced here as points); the hook bomb's
//! forward spin; teleports seen by an interpolated projectile.

use crate::csqc::{Entity, Value};
use crate::weapons::{Flying, ImpactKind};
use glam::Vec3;
use std::collections::BTreeMap;

/// `NET_CSQC_PROJECTILE`.
pub const KIND: i32 = 11;
/// `CHAN_PROJECTILE`.
pub const CHANNEL: i32 = crate::weapons::CHAN_PROJECTILE;
/// `VM_STAT_MOVEVARS_TICRATE`, `_TIMESCALE`, `_GRAVITY`.
const STAT_TICRATE: usize = 240;
const STAT_TIMESCALE: usize = 241;
const STAT_GRAVITY: usize = 242;
/// `MAX_CLIP_PLANES` of `physics_move_toss`.
const MAX_CLIP_PLANES: usize = 5;

/// What a `PROJECTILE_*` number (`client-server/projectile.qh`) draws:
/// the shot pool, the trail (`effectinfo.txt`), the looped sound, and
/// its spin in degrees per second about its up axis while flying.
pub struct Look {
    pub model: Option<ImpactKind>,
    pub trail: Option<&'static str>,
    pub sound: Option<&'static str>,
    pub spin: f32,
    /// The trail starts 10 units behind and 1 to the right
    /// (`projectile_draw`, grenades and the flak's bomb).
    pub trail_behind: bool,
}

/// `projectile_read`'s switch on `cnt`; `None` for a type the viewer does
/// not draw.
pub fn look(cnt: u8) -> Option<Look> {
    let l = |model, trail, sound| Look { model, trail, sound, spin: 0.0, trail_behind: false };
    Some(match cnt {
        1 => l(None, Some("tr_bullet"), None),
        2 => l(Some(ImpactKind::BigPellet), None, None),
        3 => l(None, Some("tr_rifle"), None),
        4 => l(Some(ImpactKind::Crylink), Some("TR_CRYLINKPLASMA"), None),
        6 => l(Some(ImpactKind::PlasmaBall), Some("TR_NEXUIZPLASMA"), Some("weapons/electro_fly.wav")),
        7 => l(Some(ImpactKind::Plasma), Some("TR_NEXUIZPLASMA"), None),
        8 => l(None, Some("fireball"), Some("weapons/fireball_fly2.wav")),
        9 => l(None, Some("firemine"), Some("weapons/fireball_fly.wav")),
        10 => Look { trail_behind: true, ..l(Some(ImpactKind::Grenade), Some("TR_KNIGHTSPIKE"), None) },
        11 => Look { spin: -1000.0, trail_behind: true, ..l(Some(ImpactKind::Grenade), Some("TR_KNIGHTSPIKE"), None) },
        12 => l(Some(ImpactKind::Hagar), Some("TR_GRENADE"), None),
        13 => l(Some(ImpactKind::HagarMine), Some("TR_GRENADE"), None),
        14 => l(Some(ImpactKind::Hlac), None, None),
        15 => l(Some(ImpactKind::HookBomb), Some("TR_KNIGHTSPIKE"), None),
        16 => l(Some(ImpactKind::Laser), None, None),
        17 => l(Some(ImpactKind::PortoBlue), Some("TR_WIZSPIKE"), None),
        18 => l(Some(ImpactKind::PortoRed), Some("TR_WIZSPIKE"), None),
        19 => l(Some(ImpactKind::Rocket), Some("TR_ROCKET"), Some("weapons/rocket_fly.wav")),
        32 => Look { trail_behind: true, ..l(Some(ImpactKind::FlakBomb), Some("TR_KNIGHTSPIKE"), None) },
        33 => Look { spin: 1000.0, ..l(Some(ImpactKind::PryAxe), None, None) },
        _ => return None,
    })
}

/// How a client-side projectile moves (`move_movetype`).
#[derive(Debug, Clone, Copy, PartialEq)]
enum Motion {
    /// Interpolated between the server's updates.
    Interpolated,
    /// `MOVETYPE_TOSS`, or `MOVETYPE_FLY` without gravity: stops at the
    /// first thing touched (`projectile_touch_stop`).
    Toss,
    /// `MOVETYPE_BOUNCE`, or `MOVETYPE_BOUNCEMISSILE` without gravity.
    Bounce,
    /// Stopped (`MOVETYPE_NONE`).
    Stopped,
}

/// One projectile.
#[derive(Debug, Clone)]
pub struct Projectile {
    pub cnt: u8,
    /// `cnt & 128`: no flight sound.
    pub silent: bool,
    motion: Motion,
    pub origin: Vec3,
    pub velocity: Vec3,
    /// Gravity factor, 0 for the full gravity (`self.gravity`).
    gravity: f32,
    /// Whether gravity pulls it (`TOSS` and `BOUNCE`, not `FLY`).
    falls: bool,
    on_ground: bool,
    /// `move_origin`, `move_velocity`, `move_time` of the client physics.
    move_origin: Vec3,
    move_velocity: Vec3,
    move_time: f64,
    move_didgravity: bool,
    pub spawn_time: f64,
    /// `iorigin1`, `iorigin2`, `itime1`, `itime2`.
    interp: (Vec3, Vec3, f64, f64),
    /// Updates noted (`IFLAG_PREVALID`, then `IFLAG_VALID` at 2).
    notes: u8,
    /// The server's angles (`sendflags & 4`), when sent.
    server_angles: Option<Vec3>,
    /// The last direction of flight, kept while it rests.
    heading: Vec3,
    /// Where it was first seen.
    start: Vec3,
    trail_from: Vec3,
    /// Its loop sound started.
    pub sounding: bool,
}

/// A trail to draw this frame: effect, from, to, velocity.
pub type Trail = (&'static str, Vec3, Vec3, Vec3);

/// The projectiles by client QuakeC entity number.
#[derive(Debug, Default)]
pub struct Projectiles {
    pub list: BTreeMap<u32, Projectile>,
    /// Removed this frame, for their sounds to stop.
    pub removed: Vec<u32>,
}

fn coord(e: &Entity, name: &str) -> Option<f32> {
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

/// `getstatf`.
fn stat(stats: &[i32], n: usize) -> f32 {
    crate::nethud::float(stats, n)
}

/// `physics_move_clip_velocity`.
fn clip_velocity(v: Vec3, normal: Vec3, overbounce: f32) -> Vec3 {
    let v = v - normal * v.dot(normal) * overbounce;
    Vec3::from(v.to_array().map(|c| if c > -0.1 && c < 0.1 { 0.0 } else { c }))
}

/// A trace for the projectiles: from, to; gives fraction, end, normal and
/// whether it started in a solid.
pub type TraceFn<'a> = &'a dyn Fn(Vec3, Vec3) -> (f32, Vec3, Vec3, bool);

impl Projectiles {
    /// `projectile_read` of an update of entity `number` (`new` when
    /// just created), at `now` on the client's clock, with the server's
    /// stats for the tick (`server_deltatime`).
    pub fn absorb(&mut self, number: u32, new: bool, e: &Entity, now: f64, stats: &[i32]) {
        if e.kind != KIND {
            return;
        }
        // `net.qc`: entities are read at the next tick's time.
        let prev = now;
        let time = prev + f64::from(stat(stats, STAT_TICRATE) * stat(stats, STAT_TIMESCALE));
        let f = coord(e, "sendflags").unwrap_or(0.0) as i32;
        if new {
            self.list.remove(&number);
        }
        let p = self.list.entry(number).or_insert_with(|| Projectile {
            cnt: 0,
            silent: false,
            motion: Motion::Interpolated,
            origin: Vec3::ZERO,
            velocity: Vec3::ZERO,
            gravity: 0.0,
            falls: false,
            on_ground: false,
            move_origin: Vec3::ZERO,
            move_velocity: Vec3::ZERO,
            move_time: 0.0,
            move_didgravity: false,
            spawn_time: time,
            interp: (Vec3::ZERO, Vec3::ZERO, 0.0, 0.0),
            notes: 0,
            server_angles: None,
            heading: Vec3::ZERO,
            start: Vec3::ZERO,
            trail_from: Vec3::ZERO,
            sounding: false,
        });
        let client_side = f & 128 != 0;
        p.on_ground = f & 64 != 0;
        if p.move_time == 0.0 {
            p.move_time = time;
            p.spawn_time = time;
        } else {
            p.move_time = p.move_time.max(time);
        }
        if f & 1 != 0 {
            p.origin = vector(e, "origin").unwrap_or(p.origin);
            if client_side {
                p.trail_from = p.origin;
                p.velocity = vector(e, "velocity").unwrap_or_default();
                p.gravity = coord(e, "gravity").unwrap_or(0.0);
                p.move_origin = p.origin;
                p.move_velocity = p.velocity;
                p.motion = if f & 8 != 0 { Motion::Bounce } else { Motion::Toss };
            } else if f & 32 == 0 && time == p.spawn_time {
                p.trail_from = p.origin;
            }
            if new {
                p.start = p.origin;
            }
        }
        if f & 2 != 0 {
            let cnt = coord(e, "cnt").unwrap_or(0.0) as u8;
            p.silent = cnt & 128 != 0;
            p.cnt = cnt & 0x7f;
        }
        if f & 4 != 0 {
            p.server_angles = vector(e, "server_angles");
        }
        if client_side {
            // `MOVETYPE_FLY` and `BOUNCEMISSILE` when without gravity.
            p.falls = p.gravity != 0.0;
        } else {
            p.motion = Motion::Interpolated;
            // `interpolate_note`.
            let dt = time - p.interp.3;
            p.interp.0 = p.interp.1;
            p.interp.1 = p.origin;
            p.notes = p.notes.saturating_add(1);
            if (p.interp.1 - p.interp.0).length() > 1000.0 || dt >= 0.2 {
                p.interp.2 = time;
                p.interp.3 = time;
            } else {
                p.interp.2 = prev;
                p.interp.3 = time;
            }
        }
    }

    /// `CSQC_Ent_Remove`: forget `number`, and stop its sound.
    pub fn remove(&mut self, number: u32) {
        if self.list.remove(&number).is_some() {
            self.removed.push(number);
        }
    }

    /// `projectile_draw` for each projectile at `time`: move it, and give
    /// the trails drawn this frame. `stats` give the gravity and the tick.
    pub fn update(&mut self, time: f64, stats: &[i32], trace: TraceFn) -> Vec<Trail> {
        let gravity = stat(stats, STAT_GRAVITY);
        let tick = f64::from(stat(stats, STAT_TICRATE));
        let mut trails = Vec::new();
        for p in self.list.values_mut() {
            let drawn = match p.motion {
                Motion::Interpolated => {
                    let (o1, o2, t1, t2) = p.interp;
                    if t1 != 0.0 && t2 != 0.0 && t1 != t2 {
                        let f = ((time - t1) / (t2 - t1)).clamp(0.0, 1.0) as f32;
                        p.origin = o1 * (1.0 - f) + o2 * f;
                    }
                    if o2 != o1 {
                        p.heading = o2 - o1;
                    }
                    // `IFLAG_VALID`: the second update came.
                    p.notes >= 2
                }
                _ => {
                    p.match_server(time, tick, gravity, trace);
                    if !p.on_ground && p.velocity != Vec3::ZERO {
                        p.heading = p.velocity;
                    }
                    time >= p.spawn_time
                }
            };
            let Some(look) = look(p.cnt) else { continue };
            let heading = p.server_angles.map_or(p.heading, |a| crate::portals::angle_vectors(Vec3::new(-a.x, a.y, a.z)).0);
            let mut trail_origin = p.origin;
            if look.trail_behind {
                let forward = heading.normalize_or(Vec3::X);
                let right = forward.cross(Vec3::Z).normalize_or(Vec3::Y);
                trail_origin += right - forward * 10.0;
            }
            if drawn && let Some(effect) = look.trail {
                trails.push((effect, p.trail_from, trail_origin, p.velocity));
            }
            p.trail_from = trail_origin;
        }
        trails
    }

    /// The projectiles to draw with the shot pools, at `time`.
    pub fn flying(&self, time: f64) -> Vec<Flying> {
        self.list
            .values()
            .filter(|p| match p.motion {
                Motion::Interpolated => p.notes >= 2,
                _ => time >= p.spawn_time,
            })
            .filter_map(|p| {
                let look = look(p.cnt)?;
                let heading = p.server_angles.map_or(p.heading, |a| crate::portals::angle_vectors(Vec3::new(-a.x, a.y, a.z)).0);
                let spinning = !p.on_ground && p.server_angles.is_none();
                Some(Flying {
                    kind: look.model?,
                    origin: p.origin,
                    velocity: p.velocity,
                    heading,
                    spin: if spinning { look.spin * (time - p.spawn_time) as f32 } else { 0.0 },
                    start: p.start,
                })
            })
            .collect()
    }
}

impl Projectile {
    /// `physics_move_match_server`: whole ticks of `physics_move_toss`,
    /// then the rest of the way to `time` without bouncing.
    fn match_server(&mut self, time: f64, tick: f64, gravity: f32, trace: TraceFn) {
        if tick <= 0.0 {
            // `physics_move_no_match_server`.
            let dt = (time - self.move_time) as f32;
            self.move_time = time;
            self.toss(dt, gravity, trace);
            self.origin = self.move_origin;
            self.velocity = self.move_velocity;
            return;
        }
        let mut dt = time - self.move_time;
        let n = (dt / tick).floor().max(0.0);
        dt -= n * tick;
        self.move_time += n * tick;
        for _ in 0..n as usize {
            self.toss(tick as f32, gravity, trace);
        }
        if dt > 0.0 && self.motion != Motion::Stopped && !self.on_ground {
            self.velocity = self.move_velocity;
            if self.move_didgravity {
                self.velocity.z -= dt as f32 * self.pull(gravity);
            }
            let (_, end, _, start_solid) = trace(self.move_origin, self.move_origin + self.velocity * dt as f32);
            if !start_solid {
                self.origin = end;
            }
        } else {
            self.velocity = self.move_velocity;
            self.origin = self.move_origin;
        }
    }

    /// The gravity pulling it, in units per second squared.
    fn pull(&self, gravity: f32) -> f32 {
        if self.gravity != 0.0 { self.gravity * gravity } else { gravity }
    }

    /// `physics_move_toss`.
    fn toss(&mut self, dt: f32, gravity: f32, trace: TraceFn) {
        self.move_didgravity = false;
        if self.motion == Motion::Stopped {
            return;
        }
        if self.on_ground {
            if self.move_velocity.z >= 1.0 / 32.0 {
                self.on_ground = false;
            } else {
                return;
            }
        }
        if self.falls {
            self.move_didgravity = true;
            self.move_velocity.z -= dt * self.pull(gravity);
        }
        let mut movetime = dt;
        for _ in 0..MAX_CLIP_PLANES {
            if movetime <= 0.0 {
                break;
            }
            let (fraction, end, normal, start_solid) = trace(self.move_origin, self.move_origin + self.move_velocity * movetime);
            if start_solid {
                break;
            }
            self.move_origin = end;
            if fraction >= 1.0 {
                break;
            }
            movetime *= 1.0 - fraction.min(1.0);
            match self.motion {
                // `projectile_touch_stop`.
                Motion::Toss => {
                    self.move_velocity = Vec3::ZERO;
                    self.motion = Motion::Stopped;
                    break;
                }
                Motion::Bounce if !self.falls => {
                    self.move_velocity = clip_velocity(self.move_velocity, normal, 2.0);
                    self.on_ground = false;
                    break;
                }
                Motion::Bounce => {
                    // `move_bounce_factor` 0.5, stop speed 60 / 800 of
                    // the gravity.
                    let stop = 60.0 / 800.0 * self.pull(gravity);
                    self.move_velocity = clip_velocity(self.move_velocity, normal, 1.5);
                    let d = normal.dot(self.move_velocity);
                    if normal.z > 0.7 && d < stop && d > -stop {
                        self.on_ground = true;
                        self.move_velocity = Vec3::ZERO;
                    } else {
                        self.on_ground = false;
                    }
                }
                _ => break,
            }
            if self.on_ground {
                break;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn entity(fields: Vec<(&str, Value)>) -> Entity {
        Entity { kind: KIND, fields: fields.into_iter().map(|(n, v)| (n.to_string(), v)).collect() }
    }

    fn stats() -> Vec<i32> {
        let mut s = vec![0; 256];
        s[STAT_TICRATE] = 0.05f32.to_bits() as i32;
        s[STAT_TIMESCALE] = 1.0f32.to_bits() as i32;
        s[STAT_GRAVITY] = 800.0f32.to_bits() as i32;
        s
    }

    /// A floor at z 0.
    fn floor(s: Vec3, e: Vec3) -> (f32, Vec3, Vec3, bool) {
        if e.z < 0.0 && s.z >= 0.0 {
            let f = s.z / (s.z - e.z);
            (f, s + (e - s) * f, Vec3::Z, false)
        } else {
            (1.0, e, Vec3::ZERO, false)
        }
    }

    #[test]
    fn interpolated_projectiles_slide_over_a_tick() {
        let mut p = Projectiles::default();
        let s = stats();
        let rocket = |x: f32| entity(vec![("sendflags", Value::Int(1 | 2)), ("origin", Value::Vector([x, 0.0, 50.0])), ("cnt", Value::Int(19))]);
        p.absorb(7, true, &rocket(0.0), 10.0, &s);
        assert!(p.flying(10.0).is_empty(), "not before a second update");
        p.absorb(7, false, &rocket(50.0), 10.05, &s);
        p.update(10.075, &s, &floor);
        let f = &p.flying(10.075)[0];
        assert_eq!(f.kind, ImpactKind::Rocket);
        assert!((f.origin.x - 25.0).abs() < 1e-3 && f.heading.x > 0.0, "{f:?}");
        assert_eq!(look(19).unwrap().sound, Some("weapons/rocket_fly.wav"));
        p.remove(7);
        assert_eq!((p.list.len(), p.removed.clone()), (0, vec![7]));
    }

    #[test]
    fn client_side_grenades_fall_bounce_and_rest() {
        let mut p = Projectiles::default();
        let s = stats();
        let grenade = entity(vec![
            ("sendflags", Value::Int(1 | 2 | 8 | 128)),
            ("origin", Value::Vector([0.0, 0.0, 100.0])),
            ("velocity", Value::Vector([100.0, 0.0, 0.0])),
            ("gravity", Value::Float(1.0)),
            ("cnt", Value::Int(11)),
        ]);
        p.absorb(3, true, &grenade, 10.0, &s);
        // Not drawn before its spawn tick.
        assert!(p.flying(10.0).is_empty());
        p.update(10.3, &s, &floor);
        let g = &p.list[&3];
        assert!(g.origin.z < 100.0 && g.origin.x > 20.0, "{:?}", g.origin);
        // It bounces off the floor and comes to rest on it.
        let mut bounced = false;
        for i in 1..200 {
            p.update(10.3 + i as f64 * 0.05, &s, &floor);
            bounced |= p.list[&3].velocity.z > 0.0;
        }
        let g = &p.list[&3];
        assert!(bounced && g.on_ground && g.origin.z.abs() < 1e-3, "{g:?}");
        // A tossed one stops at the first touch.
        let mut tossed = Projectiles::default();
        let rocket = entity(vec![
            ("sendflags", Value::Int(1 | 2 | 128)),
            ("origin", Value::Vector([0.0, 0.0, 10.0])),
            ("velocity", Value::Vector([0.0, 0.0, -100.0])),
            ("gravity", Value::Float(0.0)),
            ("cnt", Value::Int(19)),
        ]);
        tossed.absorb(4, true, &rocket, 10.0, &s);
        tossed.update(10.5, &s, &floor);
        let r = &tossed.list[&4];
        assert_eq!((r.motion, r.origin.z), (Motion::Stopped, 0.0));
    }

    #[test]
    fn grenades_trail_from_behind_and_spin() {
        let mut p = Projectiles::default();
        let s = stats();
        let grenade = entity(vec![
            ("sendflags", Value::Int(1 | 2 | 8 | 128)),
            ("origin", Value::Vector([0.0, 0.0, 500.0])),
            ("velocity", Value::Vector([100.0, 0.0, 0.0])),
            ("gravity", Value::Float(1.0)),
            ("cnt", Value::Int(11)),
        ]);
        p.absorb(3, true, &grenade, 10.0, &s);
        p.update(10.1, &s, &floor);
        let trails = p.update(10.2, &s, &floor);
        let (effect, _, to, _) = trails[0];
        let g = &p.list[&3];
        assert_eq!(effect, "TR_KNIGHTSPIKE");
        // 10 units behind along the flight, 1 to the right.
        assert!(((g.origin - to).length() - 101f32.sqrt()).abs() < 0.01, "{to} {:?}", g.origin);
        assert!(p.flying(10.2)[0].spin < -100.0);
    }
}
