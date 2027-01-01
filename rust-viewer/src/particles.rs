//! Particle effects from the game's `effectinfo.txt`, after DarkPlacesRM's
//! `cl_particles.c`.
//!
//! The file is read as `CL_Particles_LoadEffectInfo` does: each `effect
//! NAME` line starts a block, and an effect is every block of that name.
//! Keys read: `countabsolute`, `count`, `trailspacing` (which also sets
//! the count to one per `trailspacing` units), `type`, `blend`,
//! `orientation`, `color`, `tex`, `size`, `sizeincrease`, `alpha`, `time`,
//! `gravity`, `airfriction`, `originoffset`, `originjitter`,
//! `velocityoffset`, `velocityjitter`, `velocitymultiplier`, `rotate`,
//! `stretchfactor`, `underwater`, `notunderwater`, `bounce`,
//! `liquidfriction`, `lightradius`, `lightradiusfade`, `lighttime` and
//! `lightcolor`. Other keys are ignored, notably `lightshadow` (lights do
//! not cast shadows here), `lightcorona` and `lightcubemapnum`.
//!
//! Spawning follows `CL_NewParticlesFromEffectinfo`: a block adds
//! `countabsolute + count` (plus the trail length over `trailspacing` for a
//! trail) to its own accumulator and spawns one particle per whole unit,
//! along the trail or at the centre, jittered by one random vector inside
//! the unit sphere. A `type decal` block asks for one scorch mark per call
//! instead ([`DecalRequest`]).
//!
//! A block with a `lightradius` lights the scene: as a flash that shrinks
//! and dims ([`Flash`]) when it also has a `lightradiusfade` and a
//! `lighttime`, else as a light following the entity whose trail it is,
//! for that frame only ([`Particles::glows`]).
//!
//! Each frame, as in `CL_MoveParticles`: the size grows by `sizeincrease`
//! per second, the alpha (0 to 256, drawn clamped) drops by `alphafade` per
//! second, and the particle dies when its alpha or size reaches 0 or its
//! `time` is over; gravity pulls by `gravity * 800` units/s², the velocity
//! is scaled by `1 - liquidfriction * dt` in a liquid and by
//! `1 - airfriction * dt` elsewhere, then the particle moves. A particle
//! with a `bounce` stops at walls (`cl_particles_collisions 1`): it dies if
//! it starts inside one or `bounce` is negative, else it loses `bounce`
//! times its speed into the wall. Below 0.17 units/s it stops, and a
//! spark dies.
//!
//! The particles are drawn as two model copies of [`CAPACITY`] quads, one
//! additive and one alpha blended, whose vertices are rewritten every
//! frame; unused quads collapse to a point.

use std::collections::HashMap;

use glam::Vec3;
use rexuiz_assets::bsp::Vertex;

use crate::shots::View;

/// Particles alive at once for each blend; more are not spawned. Only
/// the quads in use are sent to the GPU ([`Particles::vertices`]), so a
/// high limit costs nothing until a fight fills it.
pub const CAPACITY: usize = 8192;
/// The particle font: 64 tiles in an 8 by 8 grid unless
/// `particles/particlefont.txt` gives their rectangles.
pub const FONT: &str = "particles/particlefont";
/// The effect definitions.
pub const EFFECT_INFO: &str = "effectinfo.txt";
/// `sv_gravity`, which `cl.movevars_gravity` follows.
const GRAVITY: f32 = 800.0;

/// How a particle is turned (`porientation_t`).
#[derive(Debug, Clone, Copy, PartialEq)]
enum Orientation {
    /// A square facing the camera, `size` units from the centre to a side,
    /// turned by its angle.
    Billboard,
    /// A strip along the velocity, `stretch * 0.04 * speed` units each side
    /// of the centre (at least half the size), `size` units wide each side.
    Spark,
}

/// How a particle is blended (`pblend_t`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Blend {
    /// `PBLEND_ADD`: the colour times the alpha is added.
    Add,
    /// `PBLEND_ALPHA`: mixed by its alpha.
    Alpha,
    /// `PBLEND_INVMOD`: what is behind is darkened by the colour times the
    /// alpha, as blood, whose colour is what it takes away.
    InvMod,
}

/// The mark a particle leaves where it hits a wall (`staintex`), for
/// [`crate::decals::Decals::put`].
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Stain {
    pub at: Vec3,
    pub normal: Vec3,
    /// Half-width in units.
    pub size: f32,
    /// 0 to 1, the alpha folded in: what the mark takes away.
    pub color: Vec3,
    pub tile: usize,
}

/// What a block spawns.
#[derive(Debug, Clone, Copy, PartialEq)]
enum Kind {
    Particles(Orientation, Blend),
    Decal,
    /// Beams and other types the viewer does not draw.
    Unsupported,
}

/// One `effect` block, with the defaults of `baselineparticleeffectinfo`.
#[derive(Debug, Clone)]
struct Block {
    count_absolute: f32,
    count: f32,
    trail_spacing: f32,
    kind: Kind,
    underwater: bool,
    not_underwater: bool,
    colors: (u32, u32),
    /// First tile and one past the last; a single tile when equal.
    tiles: (usize, usize),
    /// Spawn range and increase per second.
    size: (f32, f32, f32),
    /// Spawn range and fade per second.
    alpha: (f32, f32, f32),
    time: (f32, f32),
    gravity: f32,
    air_friction: f32,
    origin_offset: Vec3,
    origin_jitter: Vec3,
    velocity_offset: Vec3,
    velocity_jitter: Vec3,
    velocity_multiplier: f32,
    /// Start angle range and spin range, in degrees.
    rotate: (f32, f32, f32, f32),
    stretch: f32,
    bounce: f32,
    liquid_friction: f32,
    /// `staintex`: the first mark and one past the last, `None` for none.
    stain_tiles: Option<(usize, usize)>,
    /// `staincolor`: 0x808080 keeps the particle's own, `None` too.
    stain_colors: Option<(u32, u32)>,
    /// `stainalpha` and `stainsize`: times the particle's own.
    stain_alpha: (f32, f32),
    stain_size: (f32, f32),
    /// `lightradius`, `lightradiusfade` (units per second), `lighttime`
    /// and `lightcolor`.
    light_radius: f32,
    light_fade: f32,
    light_time: f32,
    light_color: Vec3,
}

impl Default for Block {
    fn default() -> Self {
        Self {
            count_absolute: 0.0,
            count: 0.0,
            trail_spacing: 0.0,
            kind: Kind::Particles(Orientation::Billboard, Blend::Alpha),
            underwater: false,
            not_underwater: false,
            colors: (0xFFFFFF, 0xFFFFFF),
            tiles: (63, 63),
            size: (1.0, 1.0, 0.0),
            alpha: (0.0, 256.0, 256.0),
            time: (16_777_216.0, 16_777_216.0),
            gravity: 0.0,
            air_friction: 0.0,
            origin_offset: Vec3::ZERO,
            origin_jitter: Vec3::ZERO,
            velocity_offset: Vec3::ZERO,
            velocity_jitter: Vec3::ZERO,
            velocity_multiplier: 0.0,
            rotate: (0.0, 0.0, 0.0, 0.0),
            stretch: 1.0,
            bounce: 0.0,
            liquid_friction: 0.0,
            stain_tiles: None,
            stain_colors: None,
            stain_alpha: (1.0, 1.0),
            stain_size: (2.0, 2.0),
            light_radius: 0.0,
            light_fade: 0.0,
            light_time: 16_777_216.0,
            light_color: Vec3::ZERO,
        }
    }
}

/// The `type` names and their blend and orientation (`particletype[]`).
fn particle_type(name: &str) -> Kind {
    use Blend::*;
    use Orientation::*;
    match name {
        "alphastatic" | "entityparticle" => Kind::Particles(Billboard, Alpha),
        "static" | "smoke" | "snow" | "bubble" => Kind::Particles(Billboard, Add),
        "spark" | "rain" => Kind::Particles(Spark, Add),
        "blood" => Kind::Particles(Billboard, InvMod),
        "decal" => Kind::Decal,
        _ => Kind::Unsupported,
    }
}

pub use rexuiz_assets::effects::effect_names;

/// `particles_zcurve`: the straight pieces of a bullet's curved path from
/// `start` to `end`, which a straight line would end `end_dz` higher: the
/// middle is raised by a quarter of it, both halves split again with the
/// same `end_dz`, `depth` times at most, or until a piece bends less than
/// 0.081 degrees. Each piece comes with the trail's velocity, `speed`
/// along the piece.
pub fn zcurve(start: Vec3, end: Vec3, end_dz: f32, speed: f32, depth: i32) -> Vec<(Vec3, Vec3, Vec3)> {
    let mut pieces = Vec::new();
    zcurve_into(start, end, end_dz, speed, depth, &mut pieces);
    pieces
}

fn zcurve_into(start: Vec3, end: Vec3, end_dz: f32, speed: f32, depth: i32, pieces: &mut Vec<(Vec3, Vec3, Vec3)>) {
    let mut mid = (start + end) * 0.5;
    let end_dz = end_dz * 0.25;
    mid.z += end_dz;
    let depth = depth - 1;
    if depth < 0 || (mid - start).normalize_or_zero().dot((end - start).normalize_or_zero()) > 0.999999 {
        pieces.push((start, end, (end - start).normalize_or_zero() * speed));
    } else {
        zcurve_into(start, mid, end_dz, speed, depth, pieces);
        zcurve_into(mid, end, end_dz, speed, depth, pieces);
    }
}

/// The effects of an `effectinfo.txt`.
#[derive(Default, Clone)]
pub struct EffectInfo {
    blocks: Vec<Block>,
    by_name: HashMap<String, Vec<usize>>,
}

impl EffectInfo {
    /// Parse the file. Unknown keys are skipped, as are lines before the
    /// first `effect`.
    pub fn parse(text: &str) -> Self {
        let mut info = Self::default();
        for line in text.lines() {
            let line = line.split("//").next().unwrap_or_default();
            let words: Vec<&str> = line.split_whitespace().collect();
            let Some((&key, args)) = words.split_first() else { continue };
            let num = |i: usize| args.get(i).and_then(|a| a.parse::<f32>().ok());
            let hex = |i: usize| {
                args.get(i).and_then(|a| {
                    let a = a.trim_start_matches("0x").trim_start_matches("0X");
                    u32::from_str_radix(a, 16).ok()
                })
            };
            let vec3 = || Vec3::new(num(0).unwrap_or(0.0), num(1).unwrap_or(0.0), num(2).unwrap_or(0.0));
            if key == "effect" {
                if let Some(name) = args.first() {
                    info.by_name.entry(name.to_string()).or_default().push(info.blocks.len());
                    info.blocks.push(Block::default());
                }
                continue;
            }
            let Some(b) = info.blocks.last_mut() else { continue };
            match key {
                "countabsolute" => b.count_absolute = num(0).unwrap_or(0.0),
                "count" => b.count = num(0).unwrap_or(0.0),
                "trailspacing" => {
                    b.trail_spacing = num(0).unwrap_or(0.0);
                    if b.trail_spacing > 0.0 {
                        b.count = 1.0 / b.trail_spacing;
                    }
                }
                "type" => b.kind = particle_type(args.first().copied().unwrap_or_default()),
                "blend" => {
                    if let Kind::Particles(o, _) = b.kind {
                        b.kind = match args.first().copied() {
                            Some("add") => Kind::Particles(o, Blend::Add),
                            Some("alpha") => Kind::Particles(o, Blend::Alpha),
                            Some("invmod") => Kind::Particles(o, Blend::InvMod),
                            _ => Kind::Unsupported,
                        };
                    }
                }
                "orientation" => {
                    if let Kind::Particles(_, blend) = b.kind {
                        b.kind = match args.first().copied() {
                            Some("billboard") => Kind::Particles(Orientation::Billboard, blend),
                            Some("spark") => Kind::Particles(Orientation::Spark, blend),
                            _ => Kind::Unsupported,
                        };
                    }
                }
                "underwater" => b.underwater = true,
                "notunderwater" => b.not_underwater = true,
                "color" => b.colors = (hex(0).unwrap_or(0xFFFFFF), hex(1).or(hex(0)).unwrap_or(0xFFFFFF)),
                "tex" => {
                    let first = num(0).unwrap_or(63.0) as usize;
                    b.tiles = (first, num(1).map_or(first, |n| n as usize));
                }
                "size" => b.size = (num(0).unwrap_or(1.0), num(1).unwrap_or(1.0), b.size.2),
                "sizeincrease" => b.size.2 = num(0).unwrap_or(0.0),
                "alpha" => b.alpha = (num(0).unwrap_or(0.0), num(1).unwrap_or(256.0), num(2).unwrap_or(256.0)),
                "time" => b.time = (num(0).unwrap_or(0.0), num(1).unwrap_or(0.0)),
                "gravity" => b.gravity = num(0).unwrap_or(0.0),
                "airfriction" => b.air_friction = num(0).unwrap_or(0.0),
                "originoffset" => b.origin_offset = vec3(),
                "originjitter" => b.origin_jitter = vec3(),
                "velocityoffset" => b.velocity_offset = vec3(),
                "velocityjitter" => b.velocity_jitter = vec3(),
                "velocitymultiplier" => b.velocity_multiplier = num(0).unwrap_or(0.0),
                "rotate" => b.rotate = (num(0).unwrap_or(0.0), num(1).unwrap_or(0.0), num(2).unwrap_or(0.0), num(3).unwrap_or(0.0)),
                "stretchfactor" => b.stretch = num(0).unwrap_or(1.0),
                "bounce" => b.bounce = num(0).unwrap_or(0.0),
                "liquidfriction" => b.liquid_friction = num(0).unwrap_or(0.0),
                "staintex" => b.stain_tiles = num(0).filter(|n| *n >= 0.0).map(|n| (n as usize, num(1).map_or(n, |n| n) as usize)),
                "staincolor" => b.stain_colors = hex(0).map(|c| (c, hex(1).unwrap_or(c))),
                "stainalpha" => b.stain_alpha = (num(0).unwrap_or(1.0), num(1).or(num(0)).unwrap_or(1.0)),
                "stainsize" => b.stain_size = (num(0).unwrap_or(2.0), num(1).or(num(0)).unwrap_or(2.0)),
                "stainless" => b.stain_tiles = None,
                "lightradius" => b.light_radius = num(0).unwrap_or(0.0),
                "lightradiusfade" => b.light_fade = num(0).unwrap_or(0.0),
                "lighttime" => b.light_time = num(0).unwrap_or(0.0),
                "lightcolor" => b.light_color = vec3(),
                _ => {}
            }
        }
        info
    }

    /// Whether `name` is defined.
    #[cfg(test)]
    pub fn has(&self, name: &str) -> bool {
        self.by_name.contains_key(name)
    }
}

/// A scorch mark a `type decal` block asks for, for [`crate::decals`]:
/// `CL_SpawnDecalParticleForPoint` at `origin` within `reach` units.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct DecalRequest {
    pub origin: Vec3,
    pub reach: f32,
    /// Half-width in units.
    pub size: f32,
    /// 0 to 1, the alpha folded into the colour.
    pub color: Vec3,
    pub tile: usize,
}

/// A point light: `radius` units, `color` from `lightcolor` (1 is the
/// light's full colour, more is brighter).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Light {
    pub origin: Vec3,
    pub radius: f32,
    pub color: Vec3,
}

/// A light flash (`CL_AllocLightFlash`): its intensity drops from 1 by
/// `lightradiusfade / lightradius` per second (`cl_dlights_decayradius 1`
/// and `cl_dlights_decaybrightness 1` scale both the radius and the colour
/// by it), and it goes out at 0 or after `lighttime`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Flash {
    pub light: Light,
    /// Per second.
    pub decay: f32,
    pub intensity: f32,
    /// Seconds left.
    pub life: f32,
}

impl Flash {
    /// Advance by `dt` seconds (at most 0.1, as `CL_DecayLightFlashes`).
    /// Returns whether it still shines.
    pub fn update(&mut self, dt: f32) -> bool {
        self.intensity -= dt.clamp(0.0, 0.1) * self.decay;
        self.life -= dt;
        self.life > 0.0 && self.intensity > 0.0
    }

    /// The light as it shines now.
    pub fn current(&self) -> Light {
        Light { origin: self.light.origin, radius: self.light.radius * self.intensity, color: self.light.color * self.intensity }
    }
}

/// What an effect left besides its particles.
#[derive(Debug, Default)]
pub struct Spawned {
    pub decals: Vec<DecalRequest>,
    pub flashes: Vec<Flash>,
}

/// A wall hit by a particle's move: `fraction` of the move done, the end
/// point, the wall's normal and whether the move started inside a wall.
pub type ParticleTrace<'a> = dyn Fn(Vec3, Vec3) -> (f32, Vec3, Vec3, bool) + 'a;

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
    /// Seconds left.
    life: f32,
    /// Degrees, and degrees per second.
    angle: f32,
    spin: f32,
    stretch: f32,
    bounce: f32,
    liquid_friction: f32,
    tile: usize,
    orientation: Orientation,
    blend: Blend,
    /// The mark it leaves on a wall; its place is set there.
    stain: Option<Stain>,
}

pub struct Particles {
    info: EffectInfo,
    list: Vec<Particle>,
    /// `particleaccumulator` of each block.
    accumulators: Vec<f32>,
    /// Texture rectangle `[s1, t1, s2, t2]` of each font tile.
    tiles: [[f32; 4]; 64],
    seed: u32,
    /// `cl_particles_quality` (the game's 0.5, DarkPlaces' 1): multiplies
    /// each block's `count` and trail density, not its `countabsolute`.
    pub quality: f32,
    /// The eye, and `r_drawparticles_drawdistance`: a particle further
    /// than this many times its size is not drawn (`R_DrawParticles`).
    pub seen_from: (Vec3, f32),
}

impl Particles {
    /// Whether `p`, of `blend`, is near enough to be drawn.
    fn shown(&self, p: &Particle, blend: Blend) -> bool {
        let (eye, distance) = self.seen_from;
        p.blend == blend && p.origin.distance_squared(eye) < (distance * p.size).powi(2)
    }

    /// `tiles` from [`font_tiles`].
    pub fn new(info: EffectInfo, tiles: [[f32; 4]; 64]) -> Self {
        let accumulators = vec![0.0; info.blocks.len()];
        Self { info, list: Vec::new(), accumulators, tiles, seed: 0x2545_f491, quality: 1.0, seen_from: (Vec3::ZERO, f32::INFINITY) }
    }

    /// The particles alive.
    pub fn len(&self) -> usize {
        self.list.len()
    }

    /// `pointparticles(effect, origin, velocity, 1)`. Returns the marks its
    /// decal blocks ask for and its light flashes.
    pub fn effect(&mut self, name: &str, origin: Vec3, velocity: Vec3, underwater: bool) -> Spawned {
        self.spawn_effect(name, origin, origin, velocity, underwater, false, 1.0)
    }

    /// The same with a count of `count` rather than 1 (`CL_ParticleTrail`'s
    /// `pcount`): `EF_FLAME` asks for the frame's duration each frame, so
    /// its `count` is per second.
    pub fn effect_count(&mut self, name: &str, origin: Vec3, velocity: Vec3, underwater: bool, count: f32) -> Spawned {
        self.spawn_effect(name, origin, origin, velocity, underwater, false, count)
    }

    /// `trailparticles(entity, effect, from, to)`, for an entity moving at
    /// `velocity`. Its lights are [`Particles::glows`], asked each frame.
    pub fn trail(&mut self, name: &str, from: Vec3, to: Vec3, velocity: Vec3, underwater: bool) {
        self.spawn_effect(name, from, to, velocity, underwater, true, 1.0);
    }

    /// The lights of `name` that follow an entity at `at`: those with a
    /// `lightradius` but no fading (`lighttime 0` or no `lightradiusfade`).
    pub fn glows(&self, name: &str, at: Vec3, underwater: bool) -> Vec<Light> {
        let Some(indices) = self.info.by_name.get(name) else { return Vec::new() };
        indices
            .iter()
            .map(|&i| &self.info.blocks[i])
            .filter(|b| !((b.underwater && !underwater) || (b.not_underwater && underwater)))
            .filter(|b| b.light_radius > 0.0 && !(b.light_time > 0.0 && b.light_fade > 0.0))
            .map(|b| Light { origin: at, radius: b.light_radius, color: b.light_color })
            .collect()
    }

    #[allow(clippy::too_many_arguments)]
    fn spawn_effect(&mut self, name: &str, from: Vec3, to: Vec3, velocity: Vec3, underwater: bool, trail: bool, scale: f32) -> Spawned {
        let mut spawned = Spawned::default();
        let Some(indices) = self.info.by_name.get(name).cloned() else { return spawned };
        let center = (from + to) * 0.5;
        let trail_len = (to - from).length();
        let trail_dir = (to - from).normalize_or_zero();
        // Particles of each blend, counted once: a long trail such as the
        // nex beam spawns thousands at a time.
        let mut counts = [Blend::Add, Blend::Alpha, Blend::InvMod].map(|blend| self.list.iter().filter(|q| q.blend == blend).count());
        for i in indices {
            let b = self.info.blocks[i].clone();
            if (b.underwater && !underwater) || (b.not_underwater && underwater) {
                continue;
            }
            // `CL_AllocLightFlash`, at the end of a trail or the centre.
            if b.light_radius > 0.0 && b.light_time > 0.0 && b.light_fade > 0.0 {
                let origin = if trail { to } else { center };
                spawned.flashes.push(Flash {
                    light: Light { origin, radius: b.light_radius, color: b.light_color },
                    decay: b.light_fade / b.light_radius,
                    intensity: 1.0,
                    life: b.light_time,
                });
            }
            match b.kind {
                Kind::Unsupported => continue,
                Kind::Decal => {
                    let tile = self.pick_tile(b.tiles);
                    let size = self.random_range(b.size.0, b.size.1);
                    let color = lerp_color(b.colors.0, b.colors.1, self.random());
                    let alpha = self.random_range(b.alpha.0, b.alpha.1) / 255.0;
                    spawned.decals.push(DecalRequest { origin: center, reach: b.origin_jitter.x, size, color: color * alpha, tile });
                    continue;
                }
                Kind::Particles(..) => {}
            }
            let quality = self.quality.max(0.0);
            let mut count = b.count_absolute + b.count * scale * quality;
            if trail && b.trail_spacing > 0.0 {
                count += trail_len / b.trail_spacing * quality;
            }
            if count == 0.0 {
                continue;
            }
            let (mut pos, step) = if trail { (from, trail_len / count) } else { (center, 0.0) };
            let acc = &mut self.accumulators[i];
            *acc = (*acc + count).clamp(0.0, 16384.0);
            while self.accumulators[i] >= 1.0 {
                self.accumulators[i] -= 1.0;
                let tile = self.pick_tile(b.tiles);
                if let Some(p) = self.spawn(&b, tile, pos, velocity) {
                    let count = &mut counts[p.blend as usize];
                    if *count < CAPACITY {
                        *count += 1;
                        self.list.push(p);
                    }
                }
                pos += trail_dir * step;
            }
        }
        spawned
    }

    fn pick_tile(&mut self, tiles: (usize, usize)) -> usize {
        if tiles.1 > tiles.0 { (self.random_range(tiles.0 as f32, tiles.1 as f32) as usize).min(tiles.1 - 1) } else { tiles.0 }
    }

    /// `CL_NewParticle` from a block: one random vector inside the unit
    /// sphere jitters both the origin and the velocity.
    fn spawn(&mut self, b: &Block, tile: usize, pos: Vec3, velocity: Vec3) -> Option<Particle> {
        let Kind::Particles(orientation, blend) = b.kind else { return None };
        let r = self.random_in_sphere();
        let color = lerp_color(b.colors.0, b.colors.1, self.random());
        let (alpha, size) = (self.random_range(b.alpha.0, b.alpha.1), self.random_range(b.size.0, b.size.1));
        let stain = b.stain_tiles.map(|tiles| {
            // What is left of the light, in the particle's own terms; 128
            // of 255 in `staincolor` keeps it.
            let kept = if blend == Blend::InvMod { Vec3::ONE - color } else { color };
            let kept = b.stain_colors.map_or(color, |(a, z)| (kept * lerp_color(a, z, self.random()) * (255.0 / 128.0)).min(Vec3::ONE));
            Stain {
                at: Vec3::ZERO,
                normal: Vec3::ZERO,
                size: size * self.random_range(b.stain_size.0, b.stain_size.1),
                color: (Vec3::ONE - kept) * (alpha * self.random_range(b.stain_alpha.0, b.stain_alpha.1) / 255.0),
                tile: self.pick_tile(tiles),
            }
        });
        Some(Particle {
            origin: pos + b.origin_offset + b.origin_jitter * r,
            velocity: velocity * b.velocity_multiplier + b.velocity_offset + b.velocity_jitter * r,
            color,
            alpha,
            alpha_fade: b.alpha.2,
            size,
            size_increase: b.size.2,
            air_friction: b.air_friction,
            gravity: b.gravity,
            life: self.random_range(b.time.0, b.time.1),
            angle: self.random_range(b.rotate.0, b.rotate.1),
            spin: self.random_range(b.rotate.2, b.rotate.3),
            stretch: b.stretch,
            bounce: b.bounce,
            liquid_friction: b.liquid_friction,
            tile,
            orientation,
            blend,
            stain,
        })
    }

    /// Advance by `dt` seconds and remove the dead particles. `trace`
    /// finds walls for bouncing particles, `in_liquid` says whether a point
    /// is in water, slime or lava. Returns the marks left on walls.
    pub fn update(&mut self, dt: f32, trace: &ParticleTrace<'_>, in_liquid: &dyn Fn(Vec3) -> bool) -> Vec<Stain> {
        let mut stains = Vec::new();
        self.list.retain_mut(|p| {
            p.size += p.size_increase * dt;
            p.alpha -= p.alpha_fade * dt;
            p.life -= dt;
            if p.alpha <= 0.0 || p.size <= 0.0 || p.life <= 0.0 {
                return false;
            }
            p.angle += p.spin * dt;
            p.velocity.z -= p.gravity * GRAVITY * dt;
            if p.liquid_friction > 0.0 && in_liquid(p.origin) {
                p.velocity *= 1.0 - (p.liquid_friction * dt).min(1.0);
            } else if p.air_friction > 0.0 {
                p.velocity *= 1.0 - (p.air_friction * dt).min(1.0);
            }
            let old = p.origin;
            p.origin += p.velocity * dt;
            if p.bounce != 0.0 && p.velocity != Vec3::ZERO {
                let (fraction, end, normal, start_solid) = trace(old, p.origin);
                if start_solid {
                    return false;
                }
                p.origin = end;
                if fraction < 1.0 {
                    if let Some(stain) = p.stain {
                        stains.push(Stain { at: end, normal, ..stain });
                    }
                    if p.bounce < 0.0 {
                        return false;
                    }
                    p.velocity += normal * (p.velocity.dot(normal) * -p.bounce);
                }
            }
            if p.velocity.length_squared() < 0.03 {
                if p.orientation == Orientation::Spark {
                    return false;
                }
                p.velocity = Vec3::ZERO;
            }
            true
        });
        stains
    }

    /// Whether any particle of `blend` is drawn.
    pub fn any(&self, blend: Blend) -> bool {
        self.list.iter().any(|p| self.shown(p, blend))
    }

    /// The particles of `blend` drawn, at most [`CAPACITY`].
    pub fn live(&self, blend: Blend) -> usize {
        self.list.iter().filter(|p| self.shown(p, blend)).take(CAPACITY).count()
    }

    /// The vertices of the quads of `blend` in use, 4 per particle in the
    /// order of [`quad_indices`], then collapsed ones up to `clear` quads
    /// (those drawn last time, to empty; at most [`CAPACITY`]): the GPU
    /// gets what changed, not every slot. For `Add` the alpha is folded
    /// into the colour (`PBLEND_ADD`); for `Alpha` it is the vertex alpha.
    /// The colour is divided by `overbright`, which the renderer applies
    /// to models but DarkPlacesRM not to particles.
    pub fn vertices(&self, blend: Blend, view: View, overbright: f32, clear: usize) -> Vec<Vertex> {
        let mut out = Vec::with_capacity(self.live(blend).max(clear).min(CAPACITY) * 4);
        let byte = |x: f32| (x.clamp(0.0, 1.0) * 255.0 + 0.5) as u8;
        for p in self.list.iter().filter(|p| self.shown(p, blend)).take(CAPACITY) {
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
                    let length = (p.stretch * 0.04 * speed).max(p.size * 0.5);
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
                // Its shader has no overbright.
                Blend::InvMod => {
                    let c = p.color * alpha;
                    [byte(c.x), byte(c.y), byte(c.z), 255]
                }
                Blend::Alpha => {
                    let c = p.color / overbright.max(1e-3);
                    [byte(c.x), byte(c.y), byte(c.z), byte(alpha)]
                }
            };
            let [s1, t1, s2, t2] = self.tiles[p.tile % 64];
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
        let quads = (out.len() / 4).max(clear.min(CAPACITY));
        out.resize(quads * 4, Vertex::default());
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
/// `//` comments), the 8 by 8 grid for tiles it does not list. Tiles past
/// 63 wrap around the grid, as the engine's default layout does.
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

    /// `laser_impact` and parts of `shotgun_impact` as in Rexuiz's
    /// `effectinfo.txt`, and a trail.
    const EFFECTS: &str = "
// a comment before any effect
effect laser_impact
countabsolute 1
type decal
tex 47 47
size 24 24
alpha 256 256 0
originjitter 14 14 14
lightradius 200
lightradiusfade 500
lightcolor 8 0.4 0.4
// flare effect
effect laser_impact
countabsolute 1
type static
tex 39 39
color 0xFF2010 0xFF2010
alpha 256 256 1024
size 24 24
effect laser_impact
count 128
type spark
color 0x800000 0xFF8020
alpha 256 256 1024
size 4 4
airfriction 6
velocityjitter 256 256 256
effect laser_impact
count 4
type smoke
tex 48 55
color 0x800000 0xFF8020
size 12 12
alpha 128 256 256
originjitter 1 1 1
velocitymultiplier 0.01
velocityjitter 16 16 16
sizeincrease 6
effect shotgun_impact
type alphastatic
notunderwater
tex 0 8
count 1
effect shotgun_impact
type alphastatic
tex 36 36
count 0.2
effect shotgun_impact
count 0.5
type spark
tex 40 40
gravity 1
effect TR_TEST
trailspacing 10
type smoke
notunderwater
size 3 3
velocitymultiplier -0.02
effect TR_TEST
underwater
type bubble
trailspacing 16
lightradius 150
lighttime 0
lightcolor 6 3 1
";

    fn particles() -> Particles {
        Particles::new(EffectInfo::parse(EFFECTS), font_tiles(None))
    }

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
            life: 100.0,
            angle: 0.0,
            spin: 0.0,
            stretch: 1.0,
            bounce: 0.0,
            liquid_friction: 0.0,
            tile: 63,
            orientation,
            blend: Blend::Add,
            stain: None,
        }
    }

    fn open(_: Vec3, e: Vec3) -> (f32, Vec3, Vec3, bool) {
        (1.0, e, Vec3::ZERO, false)
    }

    fn dry(_: Vec3) -> bool {
        false
    }

    /// A floor at z = 0.
    fn floor(s: Vec3, e: Vec3) -> (f32, Vec3, Vec3, bool) {
        if s.z < 0.0 {
            return (0.0, s, Vec3::Z, true);
        }
        if e.z >= 0.0 {
            return (1.0, e, Vec3::ZERO, false);
        }
        let f = s.z / (s.z - e.z);
        (f, s + (e - s) * f, Vec3::Z, false)
    }

    #[test]
    fn effect_blocks_are_parsed_with_engine_defaults() {
        let info = EffectInfo::parse(EFFECTS);
        assert_eq!(info.by_name["laser_impact"].len(), 4);
        let flare = &info.blocks[1];
        assert_eq!(flare.kind, Kind::Particles(Orientation::Billboard, Blend::Add));
        assert_eq!((flare.count_absolute, flare.tiles, flare.colors), (1.0, (39, 39), (0xFF2010, 0xFF2010)));
        let smoke = &info.blocks[3];
        assert_eq!(smoke.size, (12.0, 12.0, 6.0));
        assert_eq!(smoke.origin_jitter, Vec3::ONE);
        let spark = &info.blocks[6];
        // Untouched keys keep `baselineparticleeffectinfo`.
        assert_eq!((spark.colors, spark.alpha, spark.stretch), ((0xFFFFFF, 0xFFFFFF), (0.0, 256.0, 256.0), 1.0));
        // `trailspacing` sets the count per unit.
        assert_eq!(info.blocks[7].count, 0.1);
        assert!(info.has("TR_TEST") && !info.has("missing"));
    }

    #[test]
    fn a_laser_impact_spawns_the_flare_sparks_smoke_and_a_mark() {
        let mut p = particles();
        let spawned = p.effect("laser_impact", Vec3::new(94.0, 0.0, 0.0), -Vec3::X * 1000.0, false);
        let marks = spawned.decals;
        assert_eq!(p.len(), 1 + 128 + 4);
        assert_eq!(marks.len(), 1);
        assert_eq!((marks[0].reach, marks[0].size, marks[0].tile), (14.0, 24.0, 47));
        assert!((marks[0].color - Vec3::splat(256.0 / 255.0)).length() < 1e-5);
        let flare = p.list[0];
        assert_eq!(flare.origin, Vec3::new(94.0, 0.0, 0.0));
        assert!((flare.color - Vec3::new(1.0, 32.0 / 255.0, 16.0 / 255.0)).length() < 1e-5);
        // Sparks fly at most 256 units/s in any direction; the smoke drifts
        // 10 units/s away from the wall, plus up to 16.
        assert!(p.list[1..129].iter().all(|s| s.velocity.length() <= 256.0 + 1e-3 && s.tile == 63));
        assert!(p.list[129..].iter().all(|s| (48..55).contains(&s.tile) && (s.velocity - Vec3::NEG_X * 10.0).length() <= 16.0 + 1e-3));
    }

    #[test]
    fn pellet_impacts_add_up_fractional_counts() {
        let mut p = particles();
        // One shotgun shot: 6 pellets on the wall.
        for _ in 0..6 {
            p.effect("shotgun_impact", Vec3::new(98.0, 0.0, 0.0), -Vec3::X * 1000.0, false);
        }
        let dust = p.list.iter().filter(|s| s.blend == Blend::Alpha && s.tile < 8).count();
        let staying = p.list.iter().filter(|s| s.tile == 36).count();
        let sparks = p.list.iter().filter(|s| s.tile == 40).count();
        // 6 × 1, 6 × 0.2 = 1.2 and 6 × 0.5 = 3; the rest waits for the
        // next shot.
        assert_eq!((dust, staying, sparks), (6, 1, 3));
        // Under water the `notunderwater` dust is skipped.
        let mut p = particles();
        p.effect("shotgun_impact", Vec3::ZERO, Vec3::X, true);
        assert!(p.list.iter().all(|s| s.tile >= 8));
    }

    /// `r_drawparticles_drawdistance` times its size, in units.
    #[test]
    fn particles_far_for_their_size_are_not_drawn() {
        let mut p = particles();
        p.effect("laser_impact", Vec3::ZERO, Vec3::Z * 1000.0, false);
        let all = p.live(Blend::Add) + p.live(Blend::Alpha);
        assert!(all > 0);
        let largest = p.list.iter().map(|q| q.size).fold(0.0, f32::max);
        p.seen_from = (Vec3::X * (largest * 500.0 + 200.0), 500.0);
        assert_eq!(p.live(Blend::Add) + p.live(Blend::Alpha), 0);
        assert!(!p.any(Blend::Add) && !p.any(Blend::Alpha));
        p.seen_from.1 = 1e6;
        assert_eq!(p.live(Blend::Add) + p.live(Blend::Alpha), all);
    }

    #[test]
    fn particle_quality_scales_the_counts() {
        // The game's 0.5: 12 pellets make the dust of 6.
        let mut p = particles();
        p.quality = 0.5;
        for _ in 0..12 {
            p.effect("shotgun_impact", Vec3::new(98.0, 0.0, 0.0), -Vec3::X * 1000.0, false);
        }
        let dust = p.list.iter().filter(|s| s.blend == Blend::Alpha && s.tile < 8).count();
        assert_eq!(dust, 6);
    }

    #[test]
    fn a_trail_spaces_its_particles_along_the_path() {
        let mut p = particles();
        // 100 units at one per 10 units, plus the 0.1 count of the call.
        p.trail("TR_TEST", Vec3::ZERO, Vec3::X * 100.0, Vec3::X * 850.0, false);
        assert_eq!(p.len(), 10);
        let xs: Vec<f32> = p.list.iter().map(|s| s.origin.x).collect();
        assert!(xs.windows(2).all(|w| (w[1] - w[0] - 100.0 / 10.1).abs() < 1e-3), "{xs:?}");
        // Left behind, drifting back at 2 % of the rocket's speed.
        assert!(p.list.iter().all(|s| (s.velocity.x + 17.0).abs() < 1e-3));
        // Under water: the bubbles, not the smoke.
        let mut p = particles();
        p.trail("TR_TEST", Vec3::ZERO, Vec3::X * 100.0, Vec3::X * 850.0, true);
        assert_eq!(p.len(), 6);
    }

    #[test]
    fn particles_fade_out_like_in_the_game() {
        let mut p = particles();
        p.effect("laser_impact", Vec3::ZERO, Vec3::Z * 1000.0, false);
        // Flare and sparks fade at 1024 per second from 256: gone after a
        // quarter second. Smoke fades at 256 from 128 to 256: up to 1 s.
        for _ in 0..24 {
            p.update(0.01, &open, &dry);
        }
        assert_eq!(p.len(), 1 + 128 + 4);
        p.update(0.02, &open, &dry);
        assert_eq!(p.len(), 4);
        for _ in 0..80 {
            p.update(0.01, &open, &dry);
        }
        assert_eq!(p.len(), 0);
    }

    #[test]
    fn friction_gravity_spin_time_and_shrinking() {
        let mut p = particles();
        p.list.push(Particle { air_friction: 6.0, ..particle(Orientation::Spark, Vec3::X * 100.0) });
        p.list.push(Particle { gravity: 1.0, spin: 50.0, ..particle(Orientation::Billboard, Vec3::ZERO) });
        p.list.push(Particle { life: 0.05, ..particle(Orientation::Billboard, Vec3::ZERO) });
        p.list.push(Particle { size_increase: -100.0, ..particle(Orientation::Billboard, Vec3::ZERO) });
        p.update(0.1, &open, &dry);
        assert_eq!(p.len(), 2);
        assert!((p.list[0].velocity.x - 40.0).abs() < 1e-3);
        assert!((p.list[0].origin.x - 4.0).abs() < 1e-3);
        assert!((p.list[1].velocity.z + 80.0).abs() < 1e-3);
        assert!((p.list[1].angle - 5.0).abs() < 1e-4);
    }

    #[test]
    fn quads_face_the_camera_and_unused_ones_collapse() {
        let mut p = particles();
        p.effect("laser_impact", Vec3::new(494.0, 0.0, 0.0), -Vec3::X * 1000.0, false);
        let v = p.vertices(Blend::Add, view(), 2.0, CAPACITY);
        assert_eq!(v.len(), CAPACITY * 4);
        // Only the quads in use, or those to clear.
        let live = p.live(Blend::Add);
        assert_eq!(p.vertices(Blend::Add, view(), 2.0, 0).len(), live * 4);
        assert_eq!(p.vertices(Blend::Add, view(), 2.0, live + 10).len(), (live + 10) * 4);
        // The flare: 24 units each side, in the plane facing the camera.
        for corner in &v[..4] {
            let d = Vec3::from(corner.position) - Vec3::new(494.0, 0.0, 0.0);
            assert!(d.x.abs() < 1e-3 && (d.y.abs() - 24.0).abs() < 1e-3 && (d.z.abs() - 24.0).abs() < 1e-3, "{d:?}");
        }
        // Full alpha, halved for overbright 2: 0xFF2010 / 2.
        assert_eq!(v[0].color, [128, 16, 8, 255]);
        assert_eq!(v[0].texcoord, [0.875, 0.5]);
        assert!(v[(1 + 128 + 4) * 4..].iter().all(|c| c.position == [0.0; 3]));
        assert!(!p.any(Blend::Alpha));
        let indices = quad_indices();
        assert_eq!(indices.len(), CAPACITY * 6);
        assert_eq!(&indices[6..12], &[4, 5, 6, 4, 6, 7]);
    }

    #[test]
    fn alpha_blended_dust_keeps_its_alpha_and_turns() {
        let mut p = particles();
        p.list.push(Particle { blend: Blend::Alpha, alpha: 128.0, angle: 90.0, color: Vec3::splat(0.5), ..particle(Orientation::Billboard, Vec3::ZERO) });
        let v = p.vertices(Blend::Alpha, view(), 1.0, 0);
        assert_eq!(v[0].color, [128, 128, 128, 128]);
        // Turned a quarter: right becomes up and up becomes -right, so the
        // top left corner (-right + up) is at -up - right.
        let view = view();
        assert!((Vec3::from(v[0].position) - (-view.up - view.right) * 4.0).length() < 1e-3);
    }

    #[test]
    fn a_spark_is_a_strip_along_its_velocity() {
        let mut p = particles();
        p.list.push(Particle { stretch: 0.5, ..particle(Orientation::Spark, Vec3::Z * 400.0) });
        let v = p.vertices(Blend::Add, view(), 1.0, 0);
        // 0.5 * 0.04 * 400 = 8 units each way along Z, 4 across (Y).
        for corner in &v[..4] {
            let d = Vec3::from(corner.position);
            assert!((d.z.abs() - 8.0).abs() < 1e-3 && (d.y.abs() - 4.0).abs() < 1e-3 && d.x.abs() < 1e-3, "{d:?}");
        }
    }

    #[test]
    fn a_laser_impact_flashes_and_fades_in_four_tenths_of_a_second() {
        let mut p = particles();
        let spawned = p.effect("laser_impact", Vec3::X, Vec3::ZERO, false);
        let mut flash = spawned.flashes[0];
        assert_eq!(flash.light, Light { origin: Vec3::X, radius: 200.0, color: Vec3::new(8.0, 0.4, 0.4) });
        // 500 / 200: intensity 2.5 lost per second.
        assert!(flash.update(0.1));
        let now = flash.current();
        assert!((now.radius - 150.0).abs() < 1e-3 && (now.color.x - 6.0).abs() < 1e-3);
        for _ in 0..2 {
            assert!(flash.update(0.1));
        }
        assert!(!flash.update(0.1));
        // A trail light follows its entity, under water only when asked.
        assert_eq!(p.glows("TR_TEST", Vec3::Y, true).len(), 1);
        assert!(p.glows("TR_TEST", Vec3::Y, false).is_empty());
        assert!(p.glows("laser_impact", Vec3::Y, false).is_empty());
    }

    #[test]
    fn bouncing_particles_stop_at_walls() {
        let mut p = particles();
        let falling = Particle { gravity: 1.0, bounce: 1.5, ..particle(Orientation::Billboard, Vec3::new(10.0, 0.0, -100.0)) };
        p.list.push(Particle { origin: Vec3::Z * 0.5, ..falling });
        // Inside the floor already: gone.
        p.list.push(Particle { origin: -Vec3::Z, ..falling });
        // Bounce -1 dies on contact.
        p.list.push(Particle { origin: Vec3::Z * 0.5, bounce: -1.0, ..falling });
        // Without a bounce it goes through.
        p.list.push(Particle { origin: Vec3::Z * 0.5, bounce: 0.0, ..falling });
        p.update(0.01, &floor, &dry);
        assert_eq!(p.len(), 2);
        // On the floor, thrown back up at half its speed (1.5 - 1).
        let b = p.list[0];
        assert!(b.origin.z.abs() < 1e-4, "{:?}", b.origin);
        assert!((b.velocity.z - 54.0).abs() < 0.1, "{:?}", b.velocity);
        assert_eq!(b.velocity.x, 10.0);
        assert!(p.list[1].origin.z < 0.0);
    }

    #[test]
    fn liquid_friction_replaces_air_friction_in_water() {
        let mut p = particles();
        p.list.push(Particle { air_friction: 1.0, liquid_friction: 5.0, ..particle(Orientation::Billboard, Vec3::X * 100.0) });
        p.update(0.1, &open, &|_| true);
        assert!((p.list[0].velocity.x - 50.0).abs() < 1e-3);
        p.update(0.1, &open, &dry);
        assert!((p.list[0].velocity.x - 45.0).abs() < 1e-3);
        // Almost still: stopped, and a spark dies.
        p.list[0].velocity = Vec3::X * 0.1;
        p.list.push(particle(Orientation::Spark, Vec3::X * 0.1));
        p.update(0.01, &open, &dry);
        assert_eq!(p.len(), 1);
        assert_eq!(p.list[0].velocity, Vec3::ZERO);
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

    #[test]
    #[ignore = "needs the Rexuiz game data"]
    fn the_games_weapon_effects_are_found() {
        let mut vfs = rexuiz_assets::Vfs::new();
        for dir in rexuiz_assets::default_game_dirs() {
            vfs.mount_game_dir(&dir).unwrap();
        }
        let text = String::from_utf8_lossy(&vfs.read(EFFECT_INFO).unwrap()).into_owned();
        let info = EffectInfo::parse(&text);
        use crate::weapons::ImpactKind;
        for kind in [
            ImpactKind::Laser,
            ImpactKind::Pellet,
            ImpactKind::Bullet,
            ImpactKind::Rocket,
            ImpactKind::Grenade,
            ImpactKind::Plasma,
            ImpactKind::PlasmaBall,
            ImpactKind::PlasmaCombo,
            ImpactKind::Crylink,
            ImpactKind::CrylinkBig,
            ImpactKind::Nex,
            ImpactKind::Hagar,
            ImpactKind::HagarMine,
            ImpactKind::Hlac,
            ImpactKind::FireMine,
            ImpactKind::Fireball,
            ImpactKind::BigPellet,
            ImpactKind::Hook,
            ImpactKind::HookBomb,
        ] {
            for name in std::iter::once(kind.effect().0).chain(kind.trail()) {
                assert!(info.has(name), "{name}");
            }
        }
        // The Port-O-Launch: the balls' trail, the way out's sparkles and
        // the teleport.
        for name in ["nex_beam", "tr_bullet", "tr_rifle", "fireball_laser", "fireball_bfgdamage", "EF_FLAME", "smoke_ring", "grapple_muzzleflash", "TR_WIZSPIKE", "EF_STARDUST", "teleport"]
            .into_iter()
            .chain(crate::weapons::WEAPON_EFFECTS.iter().copied())
        {
            assert!(info.has(name), "{name}");
        }
        let mut p = Particles::new(info, font_tiles(None));
        let spawned = p.effect("rocket_explode", Vec3::ZERO, Vec3::ZERO, false);
        assert_eq!(spawned.decals.len(), 1);
        // `lightradius 400`, `lightradiusfade 750`, `lightcolor 8 4 1`.
        assert_eq!(spawned.flashes.len(), 1);
        assert_eq!(spawned.flashes[0].light.radius, 400.0);
        // `TR_ROCKET`: a light of 150 units following the rocket.
        let glows = p.glows("TR_ROCKET", Vec3::X, false);
        assert_eq!(glows, vec![Light { origin: Vec3::X, radius: 150.0, color: Vec3::new(6.0, 3.0, 1.0) }]);
        assert!(p.len() > 32 + 14 + 32, "{}", p.len());
    }

    #[test]
    fn bullet_curves_split_into_straight_pieces() {
        // Straight: one piece, at the speed along it.
        let straight = zcurve(Vec3::ZERO, Vec3::new(100.0, 0.0, 0.0), 0.0, 1000.0, 5);
        assert_eq!(straight, [(Vec3::ZERO, Vec3::new(100.0, 0.0, 0.0), Vec3::new(1000.0, 0.0, 0.0))]);
        // Falling: at most 32 pieces, joined end to end, the middle
        // raised by a quarter of `end_dz`.
        let curve = zcurve(Vec3::ZERO, Vec3::new(1000.0, 0.0, 0.0), 400.0, 1000.0, 5);
        assert!(curve.len() > 1 && curve.len() <= 32);
        assert!(curve.windows(2).all(|w| w[0].1 == w[1].0));
        assert_eq!(curve.last().unwrap().1, Vec3::new(1000.0, 0.0, 0.0));
        assert!(curve.iter().any(|p| p.1 == Vec3::new(500.0, 0.0, 100.0)));
    }

    #[test]
    fn effects_are_numbered_like_the_server() {
        let game = "effect TE_GUNSHOT\ncount 1\neffect bullet_impact // note\neffect bullet_impact\neffect a b\neffect rocket_trail\n";
        let map = "effect rocket_trail\neffect map_fog\n";
        let names = effect_names(&[game, map]);
        assert_eq!(names.len(), 39);
        assert_eq!(&names[1], "TE_GUNSHOT");
        assert_eq!(&names[36..], ["bullet_impact", "rocket_trail", "map_fog"]);
    }

    /// The game's `blood`: red by what it takes away, and a mark of the
    /// same red where it hits a wall.
    #[test]
    fn blood_darkens_and_marks_the_wall() {
        let text = "effect blood\ncountabsolute 1\ntype spark\nblend invmod\ntex 24 24\nsize 5 5\nalpha 255 255 0\ncolor 0xA8FFFF 0xA8FFFF\nbounce -1\nstaincolor 0x808080 0x808080\nstaintex 16 17\nstainsize 2 2\nvelocitymultiplier 1\n";
        let mut p = Particles::new(EffectInfo::parse(text), font_tiles(None));
        p.effect("blood", Vec3::ZERO, Vec3::X * 100.0, false);
        assert_eq!(p.live(Blend::InvMod), 1);
        let v = p.vertices(Blend::InvMod, view(), 2.0, 0);
        assert!((i32::from(v[0].color[0]) - 168).abs() <= 1 && v[0].color[1] >= 254, "{:?}", v[0].color);
        // A wall at x = 5.
        let wall = |a: Vec3, b: Vec3| if b.x > 5.0 { ((5.0 - a.x) / (b.x - a.x), Vec3::new(5.0, b.y, b.z), -Vec3::X, false) } else { (1.0, b, Vec3::ZERO, false) };
        assert!(p.update(0.01, &wall, &|_| false).is_empty());
        let stains = p.update(0.1, &wall, &|_| false);
        assert_eq!((stains.len(), p.len()), (1, 0));
        let s = stains[0];
        assert_eq!((s.normal, s.size, s.tile, s.at.x), (-Vec3::X, 10.0, 16, 5.0));
        assert!((s.color - Vec3::new(168.0 / 255.0, 1.0, 1.0)).length() < 0.01, "{}", s.color);
    }
}
