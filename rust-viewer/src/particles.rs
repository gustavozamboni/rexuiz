//! A small particle system for weapon impacts, after DarkPlacesRM's
//! `cl_particles.c`.
//!
//! Two effects of `effectinfo.txt` are built in, with their values copied
//! below (their `type decal` blocks are skipped, as the viewer has no decals
//! yet, and so are their lights):
//! - `laser_impact`: a red flare (`type static`), 128 sparks and 4 smoke
//!   puffs, all added to what is behind them (`PBLEND_ADD`);
//! - `shotgun_impact`, once per pellet hitting a wall: dark dust drifting
//!   away and dust staying (`type alphastatic`, alpha blended, spinning),
//!   and white sparks falling with gravity. Its `count 0.2` and `count 0.5`
//!   add up over pellets in a per-effect accumulator, as in the engine.
//!
//! Each frame, as in `CL_MoveParticles`: the size grows by `sizeincrease`
//! per second, the alpha (0 to 256, drawn clamped) drops by `alphafade` per
//! second and the particle dies at 0, gravity pulls by `gravity * 800`
//! units/s², the velocity is scaled by `1 - airfriction * dt`, then the
//! particle moves. Not ported: `bounce` (particles go through walls) and
//! `notunderwater`.
//!
//! The particles are drawn as two model copies of [`CAPACITY`] quads, one
//! additive and one alpha blended, whose vertices are rewritten every
//! frame; unused quads collapse to a point.

use glam::Vec3;
use rexuiz_assets::bsp::Vertex;

use crate::shots::View;
use crate::weapons::ImpactKind;

/// Particles alive at once for each blend; more are not spawned.
pub const CAPACITY: usize = 1024;
/// The particle font: 64 tiles in an 8 by 8 grid unless
/// `particles/particlefont.txt` gives their rectangles.
pub const FONT: &str = "particles/particlefont";
/// `sv_gravity`, which `cl.movevars_gravity` follows.
const GRAVITY: f32 = 800.0;

/// How a particle is turned (`porientation_t`).
#[derive(Debug, Clone, Copy, PartialEq)]
enum Orientation {
    /// A square facing the camera, `size` units from the centre to a side,
    /// turned by its angle.
    Billboard,
    /// A strip along the velocity, `0.04 * speed` units each side of the
    /// centre (at least half the size), `size` units wide each side.
    Spark,
}

/// How a particle is blended (`pblend_t`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Blend {
    /// `PBLEND_ADD`: the colour times the alpha is added.
    Add,
    /// `PBLEND_ALPHA`: mixed by its alpha.
    Alpha,
}

#[derive(Debug, Clone, Copy)]
struct Particle {
    origin: Vec3,
    velocity: Vec3,
    /// 0 to 1.
    color: Vec3,
    /// 0 to 256, and more for some effects (drawn as 256).
    alpha: f32,
    alpha_fade: f32,
    size: f32,
    size_increase: f32,
    air_friction: f32,
    gravity: f32,
    /// Degrees, and degrees per second.
    angle: f32,
    spin: f32,
    tile: usize,
    orientation: Orientation,
    blend: Blend,
}

/// One `effect` block of `effectinfo.txt`, for the keys used here. A key
/// left out has the engine's default (`baselineparticleeffectinfo`).
struct Effect {
    /// `countabsolute` plus `count` (once per call, quality 1).
    count: f32,
    orientation: Orientation,
    blend: Blend,
    /// First tile and one past the last; a single tile when equal.
    tiles: (usize, usize),
    colors: (u32, u32),
    /// Spawn alpha range and fade per second.
    alpha: (f32, f32, f32),
    size: (f32, f32),
    size_increase: f32,
    origin_jitter: f32,
    velocity_jitter: f32,
    velocity_multiplier: f32,
    air_friction: f32,
    gravity: f32,
    /// `rotate`: start angle range and spin range.
    rotate: (f32, f32, f32, f32),
}

const BASE: Effect = Effect {
    count: 0.0,
    orientation: Orientation::Billboard,
    blend: Blend::Alpha,
    tiles: (63, 63),
    colors: (0xFFFFFF, 0xFFFFFF),
    alpha: (0.0, 256.0, 256.0),
    size: (1.0, 1.0),
    size_increase: 0.0,
    origin_jitter: 0.0,
    velocity_jitter: 0.0,
    velocity_multiplier: 0.0,
    air_friction: 0.0,
    gravity: 0.0,
    rotate: (0.0, 0.0, 0.0, 0.0),
};

/// `laser_impact`.
const LASER_IMPACT: [Effect; 3] = [
    // `countabsolute 1`, `type static`, `tex 39 39`, `color 0xFF2010
    // 0xFF2010`, `alpha 256 256 1024`, `size 24 24`.
    Effect {
        count: 1.0,
        blend: Blend::Add,
        tiles: (39, 39),
        colors: (0xFF2010, 0xFF2010),
        alpha: (256.0, 256.0, 1024.0),
        size: (24.0, 24.0),
        ..BASE
    },
    // `count 128`, `type spark`, `color 0x800000 0xFF8020`, `alpha 256 256
    // 1024`, `size 4 4`, `airfriction 6`, `velocityjitter 256 256 256`.
    Effect {
        count: 128.0,
        orientation: Orientation::Spark,
        blend: Blend::Add,
        colors: (0x800000, 0xFF8020),
        alpha: (256.0, 256.0, 1024.0),
        size: (4.0, 4.0),
        velocity_jitter: 256.0,
        air_friction: 6.0,
        ..BASE
    },
    // `count 4`, `type smoke`, `tex 48 55`, `color 0x800000 0xFF8020`,
    // `size 12 12`, `alpha 128 256 256`, `originjitter 1 1 1`,
    // `velocitymultiplier 0.01`, `velocityjitter 16 16 16`, `sizeincrease 6`.
    Effect {
        count: 4.0,
        blend: Blend::Add,
        tiles: (48, 55),
        colors: (0x800000, 0xFF8020),
        alpha: (128.0, 256.0, 256.0),
        size: (12.0, 12.0),
        size_increase: 6.0,
        origin_jitter: 1.0,
        velocity_jitter: 16.0,
        velocity_multiplier: 0.01,
        ..BASE
    },
];

/// `shotgun_impact`.
const SHOTGUN_IMPACT: [Effect; 3] = [
    // Dust drifting away: `type alphastatic`, `tex 0 8`, `count 1`, `size
    // 10 20`, `sizeincrease 25`, `alpha 300 550 756`, `velocityjitter 150
    // 150 150`, `velocitymultiplier 0.2`, `airfriction 5`, `color 0x473a37
    // 0x0b0a07`, `rotate 0 360 -50 50`.
    Effect {
        count: 1.0,
        tiles: (0, 8),
        colors: (0x473a37, 0x0b0a07),
        alpha: (300.0, 550.0, 756.0),
        size: (10.0, 20.0),
        size_increase: 25.0,
        velocity_jitter: 150.0,
        velocity_multiplier: 0.2,
        air_friction: 5.0,
        rotate: (0.0, 360.0, -50.0, 50.0),
        ..BASE
    },
    // Dust staying: `type alphastatic`, `tex 36 36`, `count 0.2`, `size 10
    // 11`, `sizeincrease 74`, `alpha 200 350 500`, `velocityjitter 11 11
    // 11`, `airfriction 5`, `color 0x201d1a 0x000000`, `velocitymultiplier
    // 0.03`, `rotate 0 360 -50 50` (`bounce 6` not ported).
    Effect {
        count: 0.2,
        tiles: (36, 36),
        colors: (0x201d1a, 0x000000),
        alpha: (200.0, 350.0, 500.0),
        size: (10.0, 11.0),
        size_increase: 74.0,
        velocity_jitter: 11.0,
        velocity_multiplier: 0.03,
        air_friction: 5.0,
        rotate: (0.0, 360.0, -50.0, 50.0),
        ..BASE
    },
    // Sparks: `count 0.5`, `type spark`, `tex 40 40`, `color 0xFDFFD9
    // 0xFDFFD9`, `size 0.6 0.6`, `alpha 0 356 268`, `gravity 1`,
    // `airfriction 1.1`, `originjitter 1 1 1`, `velocityjitter 200 200 200`,
    // `velocitymultiplier 0.2` (`bounce 1.5` not ported).
    Effect {
        count: 0.5,
        orientation: Orientation::Spark,
        blend: Blend::Add,
        tiles: (40, 40),
        colors: (0xFDFFD9, 0xFDFFD9),
        alpha: (0.0, 356.0, 268.0),
        size: (0.6, 0.6),
        origin_jitter: 1.0,
        velocity_jitter: 200.0,
        velocity_multiplier: 0.2,
        air_friction: 1.1,
        gravity: 1.0,
        ..BASE
    },
];

pub struct Particles {
    list: Vec<Particle>,
    /// `particleaccumulator` of each effect block, laser then shotgun.
    accumulators: [f32; 6],
    /// Texture rectangle `[s1, t1, s2, t2]` of each font tile.
    tiles: [[f32; 4]; 64],
    seed: u32,
}

impl Particles {
    /// `tiles` from [`font_tiles`].
    pub fn new(tiles: [[f32; 4]; 64]) -> Self {
        Self { list: Vec::new(), accumulators: [0.0; 6], tiles, seed: 0x2545_f491 }
    }

    #[cfg(test)]
    pub fn len(&self) -> usize {
        self.list.len()
    }

    /// `effect_impact_read` (`client/effect_impact.qc`): the effect starts
    /// off the wall along `backoff` (6 units for the laser, 2 for a
    /// pellet) with velocity `backoff * 1000`.
    pub fn impact(&mut self, kind: ImpactKind, at: Vec3, backoff: Vec3) {
        let (effects, first, offset) = match kind {
            ImpactKind::Laser => (&LASER_IMPACT, 0, 6.0),
            ImpactKind::Pellet => (&SHOTGUN_IMPACT, 3, 2.0),
        };
        let origin = at + backoff * offset;
        let velocity = backoff * 1000.0;
        for (i, effect) in effects.iter().enumerate() {
            let acc = &mut self.accumulators[first + i];
            *acc = (*acc + effect.count).clamp(0.0, 16384.0);
            while self.accumulators[first + i] >= 1.0 {
                self.accumulators[first + i] -= 1.0;
                if self.list.iter().filter(|p| p.blend == effect.blend).count() < CAPACITY {
                    let particle = self.spawn(effect, origin, velocity);
                    self.list.push(particle);
                }
            }
        }
    }

    /// `CL_NewParticlesFromEffectinfo` for one particle. As there, one
    /// random vector inside the unit sphere jitters both the origin and
    /// the velocity.
    fn spawn(&mut self, e: &Effect, origin: Vec3, velocity: Vec3) -> Particle {
        let tile = if e.tiles.1 > e.tiles.0 {
            (self.random_range(e.tiles.0 as f32, e.tiles.1 as f32) as usize).min(e.tiles.1 - 1)
        } else {
            e.tiles.0
        };
        let r = self.random_in_sphere();
        Particle {
            origin: origin + r * e.origin_jitter,
            velocity: velocity * e.velocity_multiplier + r * e.velocity_jitter,
            color: lerp_color(e.colors.0, e.colors.1, self.random()),
            alpha: self.random_range(e.alpha.0, e.alpha.1),
            alpha_fade: e.alpha.2,
            size: self.random_range(e.size.0, e.size.1),
            size_increase: e.size_increase,
            air_friction: e.air_friction,
            gravity: e.gravity,
            angle: self.random_range(e.rotate.0, e.rotate.1),
            spin: self.random_range(e.rotate.2, e.rotate.3),
            tile,
            orientation: e.orientation,
            blend: e.blend,
        }
    }

    /// Advance by `dt` seconds and remove the faded particles.
    pub fn update(&mut self, dt: f32) {
        self.list.retain_mut(|p| {
            p.size += p.size_increase * dt;
            p.alpha -= p.alpha_fade * dt;
            if p.alpha <= 0.0 {
                return false;
            }
            p.angle += p.spin * dt;
            p.velocity.z -= p.gravity * GRAVITY * dt;
            if p.air_friction > 0.0 {
                p.velocity *= 1.0 - (p.air_friction * dt).min(1.0);
            }
            p.origin += p.velocity * dt;
            true
        });
    }

    /// Whether any particle of `blend` is alive.
    pub fn any(&self, blend: Blend) -> bool {
        self.list.iter().any(|p| p.blend == blend)
    }

    /// The vertices of the [`CAPACITY`] quads of `blend`, 4 per particle in
    /// the order of [`quad_indices`]. For `Add` the alpha is folded into
    /// the colour (`PBLEND_ADD`); for `Alpha` it is the vertex alpha. The
    /// colour is divided by `overbright`, which the renderer applies to
    /// models but DarkPlacesRM not to particles.
    pub fn vertices(&self, blend: Blend, view: View, overbright: f32) -> Vec<Vertex> {
        let mut out = Vec::with_capacity(CAPACITY * 4);
        let byte = |x: f32| (x.clamp(0.0, 1.0) * 255.0 + 0.5) as u8;
        for p in self.list.iter().filter(|p| p.blend == blend).take(CAPACITY) {
            let (axis_a, axis_b) = match p.orientation {
                Orientation::Billboard => {
                    let (sin, cos) = p.angle.to_radians().sin_cos();
                    let right = view.right * cos + view.up * sin;
                    let up = view.up * cos - view.right * sin;
                    (right * p.size, up * p.size)
                }
                Orientation::Spark => {
                    let speed = p.velocity.length();
                    let along = p.velocity.try_normalize().unwrap_or(view.up);
                    let length = (0.04 * speed).max(p.size * 0.5);
                    // `R_CalcBeam_Vertex3f`: the width is across the
                    // strip, facing the camera.
                    let to_eye = view.right.cross(view.up);
                    let across = along.cross(to_eye).try_normalize().unwrap_or(view.right);
                    (across * p.size, along * length)
                }
            };
            let alpha = (p.alpha / 256.0).min(1.0);
            let color = match blend {
                Blend::Add => {
                    let c = p.color * alpha / overbright.max(1e-3);
                    [byte(c.x), byte(c.y), byte(c.z), 255]
                }
                Blend::Alpha => {
                    let c = p.color / overbright.max(1e-3);
                    [byte(c.x), byte(c.y), byte(c.z), byte(alpha)]
                }
            };
            let [s1, t1, s2, t2] = self.tiles[p.tile];
            for (a, b, st) in [(-1.0, 1.0, [s1, t1]), (1.0, 1.0, [s2, t1]), (1.0, -1.0, [s2, t2]), (-1.0, -1.0, [s1, t2])] {
                out.push(Vertex {
                    position: (p.origin + axis_a * a + axis_b * b).into(),
                    texcoord: st,
                    lightmap_coord: [0.5, 0.5],
                    normal: [0.0, 0.0, 1.0],
                    color,
                });
            }
        }
        out.resize(CAPACITY * 4, Vertex::default());
        out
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

    /// `VectorRandom`: uniform inside the unit sphere.
    fn random_in_sphere(&mut self) -> Vec3 {
        loop {
            let v = Vec3::new(self.random_range(-1.0, 1.0), self.random_range(-1.0, 1.0), self.random_range(-1.0, 1.0));
            if v.length_squared() <= 1.0 {
                return v;
            }
        }
    }
}

/// Two triangles per quad, for [`CAPACITY`] quads.
pub fn quad_indices() -> Vec<u32> {
    quad_indices_for(CAPACITY)
}

/// Two triangles per quad of 4 vertices, for `quads` quads.
pub fn quad_indices_for(quads: usize) -> Vec<u32> {
    (0..quads as u32).flat_map(|q| [0, 1, 2, 0, 2, 3].map(|i| q * 4 + i)).collect()
}

/// A random colour between two `0xRRGGBB` values, as `CL_NewParticle`.
fn lerp_color(a: u32, b: u32, t: f32) -> Vec3 {
    let channel = |c: u32, shift: u32| ((c >> shift) & 0xFF) as f32 / 255.0;
    let rgb = |c: u32| Vec3::new(channel(c, 16), channel(c, 8), channel(c, 0));
    rgb(a).lerp(rgb(b), t)
}

/// Tile rectangles from `particlefont.txt` (`index s1 t1 s2 t2` lines,
/// `//` comments), the 8 by 8 grid for tiles it does not list.
pub fn font_tiles(text: Option<&str>) -> [[f32; 4]; 64] {
    let mut tiles: [[f32; 4]; 64] = std::array::from_fn(|i| {
        let (x, y) = ((i % 8) as f32 / 8.0, (i / 8) as f32 / 8.0);
        [x, y, x + 0.125, y + 0.125]
    });
    for line in text.unwrap_or_default().lines() {
        let line = line.split("//").next().unwrap_or_default();
        let fields: Vec<f32> = line.split_whitespace().filter_map(|f| f.parse().ok()).collect();
        if let [i, s1, t1, s2, t2] = fields[..]
            && let Some(tile) = tiles.get_mut(i as usize)
        {
            *tile = [s1, t1, s2, t2];
        }
    }
    tiles
}

/// `TEXF_RGBMULTIPLYBYALPHA`: the font is loaded with its colours
/// multiplied by its alpha, so that additive blending shows only the shape.
pub fn premultiply(rgba: &mut [u8]) {
    for px in rgba.chunks_exact_mut(4) {
        let a = u16::from(px[3]);
        for c in &mut px[..3] {
            *c = ((u16::from(*c) * a + 127) / 255) as u8;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn view() -> View {
        View::looking(Vec3::X)
    }

    fn particle(orientation: Orientation, velocity: Vec3) -> Particle {
        Particle {
            origin: Vec3::ZERO,
            velocity,
            color: Vec3::ONE,
            alpha: 256.0,
            alpha_fade: 0.0,
            size: 4.0,
            size_increase: 0.0,
            air_friction: 0.0,
            gravity: 0.0,
            angle: 0.0,
            spin: 0.0,
            tile: 63,
            orientation,
            blend: Blend::Add,
        }
    }

    #[test]
    fn a_laser_impact_spawns_the_flare_sparks_and_smoke_off_the_wall() {
        let mut p = Particles::new(font_tiles(None));
        p.impact(ImpactKind::Laser, Vec3::new(100.0, 0.0, 0.0), -Vec3::X);
        assert_eq!(p.len(), 1 + 128 + 4);
        let flare = p.list[0];
        assert_eq!(flare.origin, Vec3::new(94.0, 0.0, 0.0));
        assert_eq!(flare.tile, 39);
        assert!((flare.color - Vec3::new(1.0, 32.0 / 255.0, 16.0 / 255.0)).length() < 1e-5);
        // Sparks fly at most 256 units/s in any direction; the smoke drifts
        // 10 units/s away from the wall, plus up to 16.
        assert!(p.list[1..129].iter().all(|s| s.velocity.length() <= 256.0 + 1e-3 && s.tile == 63));
        assert!(p.list[129..].iter().all(|s| (48..55).contains(&s.tile) && (s.velocity - Vec3::NEG_X * 10.0).length() <= 16.0 + 1e-3));
        assert!(p.list.iter().all(|s| s.blend == Blend::Add));
    }

    #[test]
    fn pellet_impacts_add_up_fractional_counts() {
        let mut p = Particles::new(font_tiles(None));
        // One shotgun shot: 6 pellets on the wall.
        for _ in 0..6 {
            p.impact(ImpactKind::Pellet, Vec3::new(100.0, 0.0, 0.0), -Vec3::X);
        }
        let dust = p.list.iter().filter(|s| s.blend == Blend::Alpha && s.tile < 8).count();
        let staying = p.list.iter().filter(|s| s.tile == 36).count();
        let sparks = p.list.iter().filter(|s| s.tile == 40).count();
        // 6 × 1, 6 × 0.2 = 1.2 and 6 × 0.5 = 3; the rest waits for the
        // next shot.
        assert_eq!((dust, staying, sparks), (6, 1, 3));
        let s = p.list.iter().find(|s| s.tile == 40).unwrap();
        assert_eq!(s.orientation, Orientation::Spark);
        assert_eq!(s.blend, Blend::Add);
        assert!(p.list.iter().all(|s| s.origin.x <= 98.0 + 1.0 + 1e-3));
    }

    #[test]
    fn particles_fade_out_like_in_the_game() {
        let mut p = Particles::new(font_tiles(None));
        p.impact(ImpactKind::Laser, Vec3::ZERO, Vec3::Z);
        // Flare and sparks fade at 1024 per second from 256: gone after a
        // quarter second. Smoke fades at 256 from 128 to 256: up to 1 s.
        for _ in 0..24 {
            p.update(0.01);
        }
        assert_eq!(p.len(), 1 + 128 + 4);
        p.update(0.02);
        assert_eq!(p.len(), 4);
        for _ in 0..80 {
            p.update(0.01);
        }
        assert_eq!(p.len(), 0);
    }

    #[test]
    fn friction_gravity_and_spin_move_particles() {
        let mut p = Particles::new(font_tiles(None));
        p.list.push(Particle { air_friction: 6.0, ..particle(Orientation::Spark, Vec3::X * 100.0) });
        p.list.push(Particle { gravity: 1.0, spin: 50.0, ..particle(Orientation::Billboard, Vec3::ZERO) });
        p.update(0.1);
        assert!((p.list[0].velocity.x - 40.0).abs() < 1e-3);
        assert!((p.list[0].origin.x - 4.0).abs() < 1e-3);
        assert!((p.list[1].velocity.z + 80.0).abs() < 1e-3);
        assert!((p.list[1].angle - 5.0).abs() < 1e-4);
    }

    #[test]
    fn quads_face_the_camera_and_unused_ones_collapse() {
        let mut p = Particles::new(font_tiles(None));
        p.impact(ImpactKind::Laser, Vec3::new(500.0, 0.0, 0.0), -Vec3::X);
        let v = p.vertices(Blend::Add, view(), 2.0);
        assert_eq!(v.len(), CAPACITY * 4);
        // The flare: 24 units each side, in the plane facing the camera.
        for corner in &v[..4] {
            let d = Vec3::from(corner.position) - Vec3::new(494.0, 0.0, 0.0);
            assert!(d.x.abs() < 1e-3 && (d.y.abs() - 24.0).abs() < 1e-3 && (d.z.abs() - 24.0).abs() < 1e-3, "{d:?}");
        }
        // Full alpha, halved for overbright 2: 0xFF2010 / 2.
        assert_eq!(v[0].color, [128, 16, 8, 255]);
        assert_eq!(v[0].texcoord, [0.875, 0.5]);
        assert!(v[(1 + 128 + 4) * 4..].iter().all(|c| c.position == [0.0; 3]));
        // Nothing alpha blended.
        assert!(!p.any(Blend::Alpha));
        assert!(p.vertices(Blend::Alpha, view(), 2.0).iter().all(|c| c.position == [0.0; 3]));
        let indices = quad_indices();
        assert_eq!(indices.len(), CAPACITY * 6);
        assert_eq!(&indices[6..12], &[4, 5, 6, 4, 6, 7]);
    }

    #[test]
    fn alpha_blended_dust_keeps_its_alpha_and_turns() {
        let mut p = Particles::new(font_tiles(None));
        p.list.push(Particle { blend: Blend::Alpha, alpha: 128.0, angle: 90.0, color: Vec3::new(0.5, 0.5, 0.5), ..particle(Orientation::Billboard, Vec3::ZERO) });
        let v = p.vertices(Blend::Alpha, view(), 1.0);
        assert_eq!(v[0].color, [128, 128, 128, 128]);
        // Turned a quarter: right becomes up and up becomes -right, so the
        // top left corner (-right + up) is at -up - right.
        let view = view();
        let d = Vec3::from(v[0].position);
        let expected = (-view.up - view.right) * 4.0;
        assert!((d - expected).length() < 1e-3, "{d:?} {expected:?}");
    }

    #[test]
    fn a_spark_is_a_strip_along_its_velocity() {
        let mut p = Particles::new(font_tiles(None));
        p.list.push(particle(Orientation::Spark, Vec3::Z * 200.0));
        let v = p.vertices(Blend::Add, view(), 1.0);
        // 0.04 * 200 = 8 units each way along Z, 4 across (Y).
        for corner in &v[..4] {
            let d = Vec3::from(corner.position);
            assert!((d.z.abs() - 8.0).abs() < 1e-3 && (d.y.abs() - 4.0).abs() < 1e-3 && d.x.abs() < 1e-3, "{d:?}");
        }
    }

    #[test]
    fn the_font_layout_file_overrides_the_grid() {
        let tiles = font_tiles(Some("0 0.001953125 0.001953125 0.123046875 0.123046875\n// 60 1 1 1 1\n"));
        assert_eq!(tiles[0], [0.001953125, 0.001953125, 0.123046875, 0.123046875]);
        assert_eq!(tiles[60], [0.5, 0.875, 0.625, 1.0]);
        let mut px = [255, 255, 255, 128, 10, 20, 30, 0];
        premultiply(&mut px);
        assert_eq!(px, [128, 128, 128, 128, 0, 0, 0, 0]);
    }
}
