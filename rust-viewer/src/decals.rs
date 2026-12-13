//! Scorch marks left by impacts, after DarkPlacesRM's decal system.
//!
//! The `type decal` blocks of `laser_impact` and `shotgun_impact` in
//! `effectinfo.txt`, placed by `CL_SpawnDecalParticleForPoint`: from the
//! effect's origin, 32 traces in random directions within `originjitter`
//! units, keeping the closest wall. The mark is a square of half-width
//! `size` lying on that wall, turned like `AnglesFromVectors` of its normal.
//! It darkens what is behind it by the particle font tile times its colour
//! (`GL_ZERO, GL_ONE_MINUS_SRC_COLOR`), stays `cl_decals_time` (20 s), then
//! fades over `cl_decals_fadetime` (1 s).
//!
//! Not ported: clipping to the wall's polygons (a mark at an edge hangs in
//! the air), marks on moving brushes, `surfaceparm nomarks` (marks can land
//! on the sky), and `cl_decals_max 4096` (the viewer keeps [`CAPACITY`],
//! the oldest going first).

use glam::Vec3;
use rexuiz_assets::bsp::Vertex;

use crate::weapons::ImpactKind;

/// Marks kept at once.
pub const CAPACITY: usize = 1024;
/// `cl_decals_time` and `cl_decals_fadetime`, in seconds.
const STAY: f32 = 20.0;
const FADE: f32 = 1.0;

/// A line trace through the world: `(start, end) -> (fraction, end,
/// normal)`, the normal being zero when nothing is hit.
pub type SurfaceTrace<'a> = dyn Fn(Vec3, Vec3) -> (f32, Vec3, Vec3) + 'a;

/// The decal block of an impact effect: `originjitter`, a random tile in
/// `tex` (one past the last), `size` range, and `alpha`. Both use the
/// default colour, white.
struct Effect {
    jitter: f32,
    tiles: (usize, usize),
    size: (f32, f32),
    alpha: f32,
}

/// `laser_impact`: `tex 47 47`, `size 24 24`, `alpha 256 256 0`,
/// `originjitter 14 14 14`.
const LASER: Effect = Effect { jitter: 14.0, tiles: (47, 47), size: (24.0, 24.0), alpha: 256.0 };
/// `shotgun_impact`: `tex 56 59`, `size 5 8`, `alpha 256 256 0`,
/// `originjitter 10 10 10`.
const PELLET: Effect = Effect { jitter: 10.0, tiles: (56, 59), size: (5.0, 8.0), alpha: 256.0 };

#[derive(Debug, Clone, Copy)]
struct Decal {
    origin: Vec3,
    normal: Vec3,
    size: f32,
    /// 0 to 1, the alpha folded in.
    strength: f32,
    tile: usize,
    age: f32,
}

pub struct Decals {
    list: Vec<Decal>,
    tiles: [[f32; 4]; 64],
    seed: u32,
    /// The vertices must be rebuilt.
    dirty: bool,
}

impl Decals {
    pub fn new(tiles: [[f32; 4]; 64]) -> Self {
        Self { list: Vec::new(), tiles, seed: 0x9e37_79b9, dirty: false }
    }

    pub fn len(&self) -> usize {
        self.list.len()
    }

    /// Leave the mark of an impact effect whose particles start at
    /// `origin`, if a wall is close enough.
    pub fn impact(&mut self, kind: ImpactKind, origin: Vec3, trace: &SurfaceTrace) {
        let e = match kind {
            ImpactKind::Laser => &LASER,
            ImpactKind::Pellet => &PELLET,
        };
        let mut best: Option<(f32, Vec3, Vec3)> = None;
        for _ in 0..32 {
            let dir = self.random_in_sphere();
            let (fraction, end, normal) = trace(origin, origin + dir * e.jitter);
            if fraction < 1.0 && best.is_none_or(|b| fraction < b.0) {
                best = Some((fraction, end, normal));
            }
        }
        let Some((_, at, normal)) = best else { return };
        let tile = if e.tiles.1 > e.tiles.0 {
            (self.random_range(e.tiles.0 as f32, e.tiles.1 as f32) as usize).min(e.tiles.1 - 1)
        } else {
            e.tiles.0
        };
        let size = self.random_range(e.size.0, e.size.1);
        if self.list.len() >= CAPACITY {
            self.list.remove(0);
        }
        self.list.push(Decal { origin: at, normal, size, strength: (e.alpha / 255.0).min(1.0), tile, age: 0.0 });
        self.dirty = true;
    }

    /// Age the marks by `dt` seconds and drop the faded ones.
    pub fn update(&mut self, dt: f32) {
        let before = self.list.len();
        for d in &mut self.list {
            d.age += dt;
            if d.age > STAY {
                self.dirty = true;
            }
        }
        self.list.retain(|d| d.age < STAY + FADE);
        self.dirty |= self.list.len() != before;
    }

    /// The vertices of the [`CAPACITY`] squares when they changed since the
    /// last call, in the order of [`crate::particles::quad_indices`].
    pub fn take_vertices(&mut self) -> Option<Vec<Vertex>> {
        if !std::mem::take(&mut self.dirty) {
            return None;
        }
        let mut out = Vec::with_capacity(CAPACITY * 4);
        for d in &self.list {
            let fade = 1.0 - ((d.age - STAY) / FADE).clamp(0.0, 1.0);
            let c = (d.strength * fade * 255.0 + 0.5) as u8;
            let (right, up) = wall_axes(d.normal);
            let [s1, t1, s2, t2] = self.tiles[d.tile];
            for (a, b, st) in [(-1.0, 1.0, [s1, t1]), (1.0, 1.0, [s2, t1]), (1.0, -1.0, [s2, t2]), (-1.0, -1.0, [s1, t2])] {
                out.push(Vertex {
                    position: (d.origin + (right * a + up * b) * d.size).into(),
                    texcoord: st,
                    lightmap_coord: [0.5, 0.5],
                    normal: d.normal.into(),
                    color: [c, c, c, 255],
                });
            }
        }
        out.resize(CAPACITY * 4, Vertex::default());
        Some(out)
    }

    fn random(&mut self) -> f32 {
        self.seed ^= self.seed << 13;
        self.seed ^= self.seed >> 17;
        self.seed ^= self.seed << 5;
        (self.seed >> 8) as f32 / (1u32 << 24) as f32
    }

    fn random_range(&mut self, lo: f32, hi: f32) -> f32 {
        lo + (hi - lo) * self.random()
    }

    fn random_in_sphere(&mut self) -> Vec3 {
        loop {
            let v = Vec3::new(self.random_range(-1.0, 1.0), self.random_range(-1.0, 1.0), self.random_range(-1.0, 1.0));
            if v.length_squared() <= 1.0 {
                return v;
            }
        }
    }
}

/// The right and up vectors of `AngleVectors(AnglesFromVectors(normal))`:
/// a wall's horizontal and vertical directions, or X and Y on floors and
/// ceilings.
fn wall_axes(normal: Vec3) -> (Vec3, Vec3) {
    let yaw = if normal.x == 0.0 && normal.y == 0.0 { 0.0 } else { normal.y.atan2(normal.x) };
    let pitch = normal.z.clamp(-1.0, 1.0).asin();
    let (sy, cy) = yaw.sin_cos();
    let (sp, cp) = pitch.sin_cos();
    // Quake angle vectors with pitch up and no roll.
    let right = Vec3::new(sy, -cy, 0.0);
    let up = Vec3::new(-sp * cy, -sp * sy, cp);
    (right, up)
}

/// `effect_impact_read`: the direction an impact effect backs off from,
/// the normal of the wall found within 16 units along the flight, or
/// opposite the flight when there is none.
pub fn backoff(at: Vec3, flight_backoff: Vec3, trace: &SurfaceTrace) -> Vec3 {
    let (fraction, _, normal) = trace(at + flight_backoff * 16.0, at - flight_backoff * 16.0);
    if fraction < 1.0 && normal != Vec3::ZERO { normal } else { flight_backoff }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A wall at x = 100 facing -X.
    fn wall(start: Vec3, end: Vec3) -> (f32, Vec3, Vec3) {
        if end.x <= 100.0 || start.x > 100.0 {
            return (1.0, end, Vec3::ZERO);
        }
        let f = (100.0 - start.x) / (end.x - start.x);
        (f, start + (end - start) * f, -Vec3::X)
    }

    fn tiles() -> [[f32; 4]; 64] {
        crate::particles::font_tiles(None)
    }

    #[test]
    fn a_mark_lies_on_the_closest_wall() {
        let mut d = Decals::new(tiles());
        // The laser effect starts 6 units off the wall.
        d.impact(ImpactKind::Laser, Vec3::new(94.0, 0.0, 50.0), &wall);
        assert_eq!(d.len(), 1);
        let v = d.take_vertices().unwrap();
        // On the wall, a square of half-width 24 in its plane.
        assert!(v[..4].iter().all(|c| (c.position[0] - 100.0).abs() < 1e-3));
        let corner = |i: usize| Vec3::from(v[i].position);
        assert!(((corner(1) - corner(0)).length() - 48.0).abs() < 1e-3);
        assert!(((corner(3) - corner(0)).length() - 48.0).abs() < 1e-3);
        assert_eq!(v[0].color, [255, 255, 255, 255]);
        assert_eq!(v[0].texcoord, [47.0 % 8.0 / 8.0, 5.0 / 8.0]);
        // Nothing changed: nothing to upload.
        assert!(d.take_vertices().is_none());
    }

    #[test]
    fn no_mark_without_a_wall_in_reach() {
        let mut d = Decals::new(tiles());
        d.impact(ImpactKind::Pellet, Vec3::new(50.0, 0.0, 0.0), &wall);
        assert_eq!(d.len(), 0);
    }

    #[test]
    fn marks_stay_20_seconds_then_fade_in_one() {
        let mut d = Decals::new(tiles());
        d.impact(ImpactKind::Pellet, Vec3::new(98.0, 0.0, 0.0), &wall);
        d.take_vertices();
        d.update(19.9);
        assert!(d.take_vertices().is_none());
        d.update(0.6);
        let v = d.take_vertices().unwrap();
        assert!((v[0].color[0] as i32 - 128).abs() <= 1, "{:?}", v[0].color);
        d.update(0.6);
        assert_eq!(d.len(), 0);
        assert!(d.take_vertices().unwrap().iter().all(|c| c.position == [0.0; 3]));
    }

    #[test]
    fn the_effect_backs_off_along_the_wall_normal() {
        // A shot going down and forward into the wall.
        let flight = Vec3::new(1.0, 0.0, -1.0).normalize();
        let back = backoff(Vec3::new(100.0, 0.0, 0.0), -flight, &wall);
        assert_eq!(back, -Vec3::X);
        // No wall near: opposite the flight.
        let open = |_: Vec3, e: Vec3| (1.0, e, Vec3::ZERO);
        assert_eq!(backoff(Vec3::ZERO, -flight, &open), -flight);
    }

    #[test]
    fn wall_axes_follow_quake_angle_vectors() {
        let (r, u) = wall_axes(Vec3::X);
        assert!((r - Vec3::NEG_Y).length() < 1e-5 && (u - Vec3::Z).length() < 1e-5);
        let (r, u) = wall_axes(Vec3::Z);
        assert!(r.dot(Vec3::Z).abs() < 1e-5 && u.dot(Vec3::Z).abs() < 1e-5 && r.dot(u).abs() < 1e-5);
    }
}
