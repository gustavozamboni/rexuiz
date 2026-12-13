//! A small particle system for weapon impacts, after DarkPlacesRM's
//! `cl_particles.c`.
//!
//! Only `laser_impact` from `effectinfo.txt` is built in, with its values
//! copied below: a red flare (`type static`), 128 sparks (`type spark`) and
//! 4 smoke puffs (`type smoke`), all added to what is behind them
//! (`PBLEND_ADD`). Not drawn: its scorch decal and its red light, as the
//! viewer has neither decals nor dynamic lights.
//!
//! Each frame, as in `CL_MoveParticles`: the size grows by `sizeincrease`
//! per second, the alpha (0 to 256) drops by `alphafade` per second and
//! the particle dies at 0, the velocity is scaled by `1 - airfriction * dt`,
//! then the particle moves. Particles do not collide (`bounce 0`).
//!
//! The particles are drawn as one model copy of [`CAPACITY`] quads whose
//! vertices are rewritten every frame; unused quads collapse to a point.

use glam::Vec3;
use rexuiz_assets::bsp::Vertex;

use crate::shots::View;

/// Particles alive at once; more are not spawned.
pub const CAPACITY: usize = 1024;
/// The particle font: 64 tiles in an 8 by 8 grid unless
/// `particles/particlefont.txt` gives their rectangles.
pub const FONT: &str = "particles/particlefont";

/// How a particle is turned (`porientation_t`).
#[derive(Debug, Clone, Copy, PartialEq)]
enum Orientation {
    /// A square facing the camera, `size` units from the centre to a side.
    Billboard,
    /// A strip along the velocity, `stretch * 0.04 * speed` units each side
    /// of the centre (at least half the size), `size` units wide each side.
    Spark,
}

#[derive(Debug, Clone, Copy)]
struct Particle {
    origin: Vec3,
    velocity: Vec3,
    /// 0 to 1.
    color: Vec3,
    /// 0 to 256.
    alpha: f32,
    alpha_fade: f32,
    size: f32,
    size_increase: f32,
    air_friction: f32,
    tile: usize,
    orientation: Orientation,
}

/// One `effect` block of `effectinfo.txt`, for the keys `laser_impact` uses.
struct Effect {
    count: usize,
    orientation: Orientation,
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
}

/// `laser_impact` in `effectinfo.txt` (the `type decal` block is skipped).
const LASER_IMPACT: [Effect; 3] = [
    // Flare: `countabsolute 1`, `tex 39 39`, `color 0xFF2010 0xFF2010`,
    // `alpha 256 256 1024`, `size 24 24`.
    Effect {
        count: 1,
        orientation: Orientation::Billboard,
        tiles: (39, 39),
        colors: (0xFF2010, 0xFF2010),
        alpha: (256.0, 256.0, 1024.0),
        size: (24.0, 24.0),
        size_increase: 0.0,
        origin_jitter: 0.0,
        velocity_jitter: 0.0,
        velocity_multiplier: 0.0,
        air_friction: 0.0,
    },
    // Sparks: `count 128`, `color 0x800000 0xFF8020`, `alpha 256 256 1024`,
    // `size 4 4`, `airfriction 6`, `velocityjitter 256 256 256`; the
    // default tile is 63 (`tex_particle`).
    Effect {
        count: 128,
        orientation: Orientation::Spark,
        tiles: (63, 63),
        colors: (0x800000, 0xFF8020),
        alpha: (256.0, 256.0, 1024.0),
        size: (4.0, 4.0),
        size_increase: 0.0,
        origin_jitter: 0.0,
        velocity_jitter: 256.0,
        velocity_multiplier: 0.0,
        air_friction: 6.0,
    },
    // Smoke: `count 4`, `tex 48 55`, `color 0x800000 0xFF8020`,
    // `size 12 12`, `alpha 128 256 256`, `originjitter 1 1 1`,
    // `velocitymultiplier 0.01`, `velocityjitter 16 16 16`,
    // `sizeincrease 6`.
    Effect {
        count: 4,
        orientation: Orientation::Billboard,
        tiles: (48, 55),
        colors: (0x800000, 0xFF8020),
        alpha: (128.0, 256.0, 256.0),
        size: (12.0, 12.0),
        size_increase: 6.0,
        origin_jitter: 1.0,
        velocity_jitter: 16.0,
        velocity_multiplier: 0.01,
        air_friction: 0.0,
    },
];

pub struct Particles {
    list: Vec<Particle>,
    /// Texture rectangle `[s1, t1, s2, t2]` of each font tile.
    tiles: [[f32; 4]; 64],
    seed: u32,
}

impl Particles {
    /// `tiles` from [`font_tiles`].
    pub fn new(tiles: [[f32; 4]; 64]) -> Self {
        Self { list: Vec::new(), tiles, seed: 0x2545_f491 }
    }

    pub fn len(&self) -> usize {
        self.list.len()
    }

    /// `EFFECT_IMPACT_LASER` (`client/effect_impact.qc`): `laser_impact` 6
    /// units off the wall along `backoff`, with velocity `backoff * 1000`.
    pub fn laser_impact(&mut self, at: Vec3, backoff: Vec3) {
        let origin = at + backoff * 6.0;
        let velocity = backoff * 1000.0;
        for effect in &LASER_IMPACT {
            for _ in 0..effect.count {
                if self.list.len() >= CAPACITY {
                    return;
                }
                let particle = self.spawn(effect, origin, velocity);
                self.list.push(particle);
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
            tile,
            orientation: e.orientation,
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
            if p.air_friction > 0.0 {
                p.velocity *= 1.0 - (p.air_friction * dt).min(1.0);
            }
            p.origin += p.velocity * dt;
            true
        });
    }

    /// The vertices of the [`CAPACITY`] quads, 4 per particle in the order
    /// of [`quad_indices`]. The alpha is folded into the colour as for
    /// `PBLEND_ADD`, and the colour divided by `overbright`, which the
    /// renderer applies to models but DarkPlacesRM not to particles.
    pub fn vertices(&self, view: View, overbright: f32) -> Vec<Vertex> {
        let mut out = Vec::with_capacity(CAPACITY * 4);
        for p in self.list.iter().take(CAPACITY) {
            let (axis_a, axis_b) = match p.orientation {
                Orientation::Billboard => (view.right * p.size, view.up * p.size),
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
            let c = p.color * (p.alpha / 256.0) / overbright.max(1e-3);
            let byte = |x: f32| (x.clamp(0.0, 1.0) * 255.0 + 0.5) as u8;
            let color = [byte(c.x), byte(c.y), byte(c.z), 255];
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
    (0..CAPACITY as u32).flat_map(|q| [0, 1, 2, 0, 2, 3].map(|i| q * 4 + i)).collect()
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

    #[test]
    fn a_laser_impact_spawns_the_flare_sparks_and_smoke_off_the_wall() {
        let mut p = Particles::new(font_tiles(None));
        p.laser_impact(Vec3::new(100.0, 0.0, 0.0), -Vec3::X);
        assert_eq!(p.len(), 1 + 128 + 4);
        let flare = p.list[0];
        assert_eq!(flare.origin, Vec3::new(94.0, 0.0, 0.0));
        assert_eq!(flare.tile, 39);
        assert!((flare.color - Vec3::new(1.0, 32.0 / 255.0, 16.0 / 255.0)).length() < 1e-5);
        // Sparks fly at most 256 units/s in any direction; the smoke drifts
        // 10 units/s away from the wall, plus up to 16.
        assert!(p.list[1..129].iter().all(|s| s.velocity.length() <= 256.0 + 1e-3 && s.tile == 63));
        assert!(p.list[129..].iter().all(|s| (48..55).contains(&s.tile) && (s.velocity - Vec3::NEG_X * 10.0).length() <= 16.0 + 1e-3));
    }

    #[test]
    fn particles_fade_out_like_in_the_game() {
        let mut p = Particles::new(font_tiles(None));
        p.laser_impact(Vec3::ZERO, Vec3::Z);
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
    fn air_friction_slows_the_sparks() {
        let mut p = Particles::new(font_tiles(None));
        p.list.push(Particle {
            origin: Vec3::ZERO,
            velocity: Vec3::X * 100.0,
            color: Vec3::ONE,
            alpha: 256.0,
            alpha_fade: 0.0,
            size: 4.0,
            size_increase: 0.0,
            air_friction: 6.0,
            tile: 63,
            orientation: Orientation::Spark,
        });
        p.update(0.1);
        assert!((p.list[0].velocity.x - 40.0).abs() < 1e-3);
        assert!((p.list[0].origin.x - 4.0).abs() < 1e-3);
    }

    #[test]
    fn quads_face_the_camera_and_unused_ones_collapse() {
        let mut p = Particles::new(font_tiles(None));
        p.laser_impact(Vec3::new(500.0, 0.0, 0.0), -Vec3::X);
        let v = p.vertices(view(), 2.0);
        assert_eq!(v.len(), CAPACITY * 4);
        // The flare: 24 units each side, in the plane facing the camera.
        for corner in &v[..4] {
            let d = Vec3::from(corner.position) - Vec3::new(494.0, 0.0, 0.0);
            assert!(d.x.abs() < 1e-3 && (d.y.abs() - 24.0).abs() < 1e-3 && (d.z.abs() - 24.0).abs() < 1e-3, "{d:?}");
        }
        // Full alpha, halved for overbright 2: 0xFF2010 / 2.
        assert_eq!(v[0].color, [128, 16, 8, 255]);
        assert_eq!(v[0].texcoord, [39.0 % 8.0 / 8.0, 4.0 / 8.0]);
        assert!(v[(1 + 128 + 4) * 4..].iter().all(|c| c.position == [0.0; 3]));
        let indices = quad_indices();
        assert_eq!(indices.len(), CAPACITY * 6);
        assert_eq!(&indices[6..12], &[4, 5, 6, 4, 6, 7]);
    }

    #[test]
    fn a_spark_is_a_strip_along_its_velocity() {
        let mut p = Particles::new(font_tiles(None));
        p.list.push(Particle {
            origin: Vec3::ZERO,
            velocity: Vec3::Z * 200.0,
            color: Vec3::ONE,
            alpha: 256.0,
            alpha_fade: 0.0,
            size: 4.0,
            size_increase: 0.0,
            air_friction: 0.0,
            tile: 63,
            orientation: Orientation::Spark,
        });
        let v = p.vertices(view(), 1.0);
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
