//! Approximate lighting for a map turned into a BSP without compiling
//! ([`crate::mapfile::compile`], realtime mode): lightmaps and vertex
//! colours baked in a moment from the map's own lights, so what a map
//! maker places shows roughly as the compiler would light it.
//!
//! What is lit, close to q3map2's defaults:
//! - `light` entities: `light` (300 when missing) times
//!   [`POINT_SCALE`] over the distance squared, or `light` minus the
//!   distance with `spawnflags` bit 1 (linear); `_color` normalised so
//!   its largest part is 1;
//! - surfaces of a `q3map_surfacelight` shader: a light at each face's
//!   middle, the value times the face's area times [`AREA_SCALE`],
//!   shining out of its front only;
//! - the sun of a sky shader's `q3map_sun` / `q3map_sunExt`: its
//!   intensity where the sky is seen in its direction;
//! - the worldspawn's `_ambient` (or `ambient`) everywhere, in `_color`,
//!   and `_minlight` as a floor.
//!
//! Every light casts shadows through the map's solid brushes ([`Collision`]).
//! Not done: bounces, light filtering through glass, the light grid for
//! models, `_deviance`, spot lights' cones (`target`), `_falloff`.
//!
//! Values are in lightmap units: 128 shows a texture as it is (the
//! renderer doubles lightmaps, as Quake 3's overbright does), at most 255.

use crate::bsp::{Bsp, FaceKind, INTERNAL_LIGHTMAP_SIZE};
use crate::collision::Collision;
use crate::entities::Entity;

type V3 = [f32; 3];

/// q3map2's `pointScale`: a point light's value is multiplied by this
/// and divided by the distance squared.
pub const POINT_SCALE: f32 = 7500.0;
/// q3map2's `areaScale` for surface lights.
pub const AREA_SCALE: f32 = 0.25;
/// A luxel's size in units at `_lightmapscale 1` (q3map2's `-samplesize`
/// default).
pub const SAMPLE_SIZE: f32 = 16.0;
/// Light below this is not traced (a light's reach ends there).
const CUTOFF: f32 = 1.0;
/// How far the sun's shadow rays look for the sky.
const SUN_REACH: f32 = 16384.0;
const CONTENTS_SOLID: i32 = 1;
const SURF_SKY: i32 = 4;

/// A light at a point, from a `light` entity or a lit surface.
#[derive(Debug, Clone, PartialEq)]
pub struct PointLight {
    pub origin: V3,
    /// The value times [`POINT_SCALE`] (or [`AREA_SCALE`] and the area);
    /// a linear light's value as it is.
    pub photons: f32,
    /// Largest part 1.
    pub color: V3,
    /// `spawnflags` bit 1: the value minus the distance.
    pub linear: bool,
    /// A surface light's front: it shines on that side only.
    pub facing: Option<V3>,
}

impl PointLight {
    /// How far it reaches, before shadows.
    fn reach(&self) -> f32 {
        if self.linear { self.photons } else { (self.photons / CUTOFF).sqrt() }
    }
}

/// A sky shader's sun.
#[derive(Debug, Clone, PartialEq)]
pub struct Sun {
    /// Unit vector toward the sun.
    pub direction: V3,
    pub color: V3,
    pub intensity: f32,
}

impl Sun {
    /// `q3map_sun r g b intensity yaw elevation` (degrees), as the shader
    /// writes it.
    pub fn from_shader([r, g, b, intensity, yaw, elevation]: [f32; 6]) -> Self {
        let (yaw, elevation) = (yaw.to_radians(), elevation.to_radians());
        let direction = [yaw.cos() * elevation.cos(), yaw.sin() * elevation.cos(), elevation.sin()];
        Self { direction, color: normalised([r, g, b]), intensity }
    }
}

/// Everything that lights a map.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Lighting {
    pub ambient: V3,
    pub minlight: f32,
    pub suns: Vec<Sun>,
    pub lights: Vec<PointLight>,
    /// A luxel's size in units (`_lightmapscale` times [`SAMPLE_SIZE`]).
    pub sample: f32,
}

fn dot(a: V3, b: V3) -> f32 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}
fn sub(a: V3, b: V3) -> V3 {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}
fn add(a: V3, b: V3) -> V3 {
    [a[0] + b[0], a[1] + b[1], a[2] + b[2]]
}
fn scale(a: V3, s: f32) -> V3 {
    [a[0] * s, a[1] * s, a[2] * s]
}
fn cross(a: V3, b: V3) -> V3 {
    [a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0]]
}

/// `c` with its largest part 1 (white for black).
fn normalised(c: V3) -> V3 {
    let m = c[0].max(c[1]).max(c[2]);
    if m <= 0.0 { [1.0; 3] } else { scale(c, 1.0 / m) }
}

fn color_key(e: &Entity, key: &str) -> Option<V3> {
    e.vec3(key).map(normalised)
}

impl Lighting {
    /// The lights of `entities` (the worldspawn's keys, `light`s), `suns`
    /// from the sky shaders.
    pub fn from_entities(entities: &[Entity], suns: Vec<Sun>) -> Self {
        let world = entities.iter().find(|e| e.classname() == "worldspawn");
        let ambient_value = world.and_then(|w| w.float("_ambient").or_else(|| w.float("ambient"))).unwrap_or(0.0);
        let world_color = world.and_then(|w| color_key(w, "_color")).unwrap_or([1.0; 3]);
        let lightmapscale = world.and_then(|w| w.float("_lightmapscale")).filter(|s| *s > 0.0).unwrap_or(1.0);
        let lights = entities
            .iter()
            .filter(|e| e.classname() == "light")
            .filter_map(|e| {
                let origin = e.vec3("origin")?;
                let value = e.float("light").or_else(|| e.float("_light")).unwrap_or(300.0);
                let linear = e.float("spawnflags").is_some_and(|f| f as i32 & 1 != 0);
                (value > 0.0).then(|| PointLight { origin, photons: if linear { value } else { value * POINT_SCALE }, color: color_key(e, "_color").unwrap_or([1.0; 3]), linear, facing: None })
            })
            .collect();
        Self {
            ambient: scale(world_color, ambient_value),
            minlight: world.and_then(|w| w.float("_minlight")).unwrap_or(0.0),
            suns,
            lights,
            sample: SAMPLE_SIZE * lightmapscale,
        }
    }

    /// Whether anything lights the map: without, a bake would leave it
    /// black, so the caller keeps its plain shading.
    pub fn is_lit(&self) -> bool {
        !self.suns.is_empty() || !self.lights.is_empty() || self.ambient.iter().any(|c| *c > 0.0)
    }

    /// The light at `p` on a surface facing `n` (a unit vector), in
    /// lightmap units, shadows traced through `collision`.
    pub fn at(&self, collision: &Collision, p: V3, n: V3) -> V3 {
        let mut c = self.ambient;
        let from = add(p, scale(n, 0.5));
        for sun in &self.suns {
            let angle = dot(n, sun.direction);
            if angle <= 0.0 {
                continue;
            }
            let t = collision.trace(from, add(from, scale(sun.direction, SUN_REACH)), [0.0; 3], [0.0; 3], CONTENTS_SOLID);
            if t.fraction >= 1.0 || t.surface_flags & SURF_SKY != 0 {
                c = add(c, scale(sun.color, sun.intensity * angle));
            }
        }
        for light in &self.lights {
            let to = sub(light.origin, from);
            let d2 = dot(to, to).max(1.0);
            let reach = light.reach();
            if d2 > reach * reach {
                continue;
            }
            let d = d2.sqrt();
            let dir = scale(to, 1.0 / d);
            let mut angle = dot(n, dir);
            if let Some(f) = light.facing {
                angle *= (-dot(f, dir)).max(0.0);
            }
            if angle <= 0.0 {
                continue;
            }
            let value = if light.linear { (light.photons - d).max(0.0) } else { light.photons / d2 } * angle;
            if value < CUTOFF {
                continue;
            }
            if collision.trace(from, light.origin, [0.0; 3], [0.0; 3], CONTENTS_SOLID).fraction < 1.0 {
                continue;
            }
            c = add(c, scale(light.color, value));
        }
        c.map(|x| x.max(self.minlight))
    }
}

/// `c` as lightmap bytes: too bright keeps its hue (scaled down to 255).
fn bytes(c: V3) -> [u8; 3] {
    let m = c[0].max(c[1]).max(c[2]);
    let c = if m > 255.0 { scale(c, 255.0 / m) } else { c };
    c.map(|x| x.clamp(0.0, 255.0) as u8)
}

/// The surface lights of `bsp`: a [`PointLight`] at each face of a shader
/// whose `surface_light(shader)` is above 0, its area's worth, shining
/// out of its front.
pub fn surface_lights(bsp: &Bsp, surface_light: &dyn Fn(usize) -> f32) -> Vec<PointLight> {
    let mut out = Vec::new();
    for face in &bsp.faces {
        let value = usize::try_from(face.shader).map_or(0.0, surface_light);
        if value <= 0.0 || face.kind != FaceKind::Polygon {
            continue;
        }
        let corners: Vec<V3> = (0..face.vertex_count).filter_map(|k| bsp.vertices.get((face.first_vertex + k) as usize).map(|v| v.position)).collect();
        let Some(&first) = corners.first() else { continue };
        let area: f32 = corners.windows(2).skip(1).map(|w| dot(cross(sub(w[0], first), sub(w[1], first)), cross(sub(w[0], first), sub(w[1], first))).sqrt() / 2.0).sum();
        let middle = scale(corners.iter().fold([0.0; 3], |a, c| add(a, *c)), 1.0 / corners.len() as f32);
        if area > 0.0 {
            out.push(PointLight { origin: add(middle, scale(face.normal, 2.0)), photons: value * area * AREA_SCALE, color: [1.0; 3], linear: false, facing: Some(face.normal) });
        }
    }
    out
}

/// A planar face's lightmap: its luxels' size, where luxel (0, 0) is in
/// the two axes it is projected on, how many each way, the light; and
/// the face's box, to know which lights reach it.
#[derive(Debug, Clone)]
struct FaceLight {
    face: usize,
    axes: (usize, usize),
    min: [f32; 2],
    sample: f32,
    size: [usize; 2],
    luxels: Vec<V3>,
    lo: V3,
    hi: V3,
    /// Lit at [`ROUGH`] times the luxel size, for a quick look after a
    /// light changed: a full bake makes it again.
    rough: bool,
}

/// How much larger the luxels of a face lit again for a changed light
/// are, so the change shows at once (16 times fewer luxels); the full
/// bake follows in the background ([`bake_map`]).
pub const ROUGH: f32 = 4.0;

/// The corners of face `index`.
fn corners(bsp: &Bsp, index: usize) -> Vec<V3> {
    let face = &bsp.faces[index];
    (0..face.vertex_count).filter_map(|k| bsp.vertices.get((face.first_vertex + k) as usize).map(|v| v.position)).collect()
}

/// What makes a face's luxels: its corners (to an eighth of a unit), its
/// normal and the luxel size asked for.
fn face_key(bsp: &Bsp, index: usize, sample: f32) -> u64 {
    use std::hash::{Hash, Hasher};
    let mut h = std::collections::hash_map::DefaultHasher::new();
    for c in corners(bsp, index) {
        c.map(|x| (x * 8.0).round() as i64).hash(&mut h);
    }
    bsp.faces[index].normal.map(|x| (x * 4096.0).round() as i64).hash(&mut h);
    sample.to_bits().hash(&mut h);
    h.finish()
}

/// Light the face `index` of `bsp`: luxels on its plane, each at most
/// `lighting.sample` apart (more on a face too big for a lightmap page).
fn light_face(bsp: &Bsp, index: usize, collision: &Collision, lighting: &Lighting) -> Option<FaceLight> {
    let n = bsp.faces[index].normal;
    let corners = corners(bsp, index);
    if corners.len() < 3 {
        return None;
    }
    // The plane is projected on the two axes it faces least.
    let axis = (0..3).max_by(|&a, &b| n[a].abs().total_cmp(&n[b].abs()))?;
    let axes = ((axis + 1) % 3, (axis + 2) % 3);
    let (mut lo, mut hi) = ([f32::MAX; 3], [f32::MIN; 3]);
    for c in &corners {
        for k in 0..3 {
            lo[k] = lo[k].min(c[k]);
            hi[k] = hi[k].max(c[k]);
        }
    }
    let min = [lo[axes.0], lo[axes.1]];
    let extent = [hi[axes.0] - lo[axes.0], hi[axes.1] - lo[axes.1]];
    let sample = lighting.sample.max(extent[0].max(extent[1]) / (INTERNAL_LIGHTMAP_SIZE as f32 - 2.0));
    let size = [(extent[0] / sample).floor() as usize + 2, (extent[1] / sample).floor() as usize + 2];
    let d = dot(corners[0], n);
    let middle = scale(corners.iter().fold([0.0; 3], |a, c| add(a, *c)), 1.0 / corners.len() as f32);
    let mut luxels = Vec::with_capacity(size[0] * size[1]);
    for j in 0..size[1] {
        for i in 0..size[0] {
            let mut p = [0.0; 3];
            p[axes.0] = min[0] + i as f32 * sample;
            p[axes.1] = min[1] + j as f32 * sample;
            p[axis] = (d - n[axes.0] * p[axes.0] - n[axes.1] * p[axes.1]) / n[axis];
            // A luxel past the face's edge may be in a wall: toward the
            // middle until it is not, so edges are not black.
            for _ in 0..4 {
                if collision.point_contents(add(p, scale(n, 0.5))) & CONTENTS_SOLID == 0 {
                    break;
                }
                p = scale(add(p, middle), 0.5);
            }
            luxels.push(lighting.at(collision, p, n));
        }
    }
    Some(FaceLight { face: index, axes, min, sample, size, luxels, lo, hi, rough: false })
}

/// What a bake leaves for the next one ([`bake`]): the lighting and each
/// planar face's luxels, by what makes them.
#[derive(Debug, Clone, Default)]
pub struct BakeCache {
    lighting: Lighting,
    faces: std::collections::HashMap<u64, FaceLight>,
}

/// What [`bake`] did.
#[derive(Debug, Clone)]
pub struct Baked {
    /// Luxels lit now, and taken from the earlier bake.
    pub luxels: usize,
    pub reused: usize,
    /// Faces were taken from an earlier bake of other geometry (their
    /// shadows may be out of date), or lit roughly for a light that
    /// changed ([`ROUGH`]): a full bake fixes them.
    pub stale: bool,
    pub cache: BakeCache,
}

/// Whether light `l` can reach the box `lo`..`hi`.
fn reaches(l: &PointLight, lo: V3, hi: V3) -> bool {
    let d2: f32 = (0..3).map(|k| (l.origin[k] - l.origin[k].clamp(lo[k], hi[k])).powi(2)).sum();
    d2 <= l.reach() * l.reach()
}

/// Bake `lighting` into `bsp`: lightmap pages for its planar faces and
/// vertex colours where no lightmap covers. Uses every core.
///
/// With `previous`, a face made as before keeps its luxels unless a
/// light that changed reaches it; the suns, the ambient and the luxel
/// size must be the same, else nothing is kept. Faces a changed light
/// reaches are lit roughly ([`ROUGH`]) then, and the bake is stale.
/// `None` when `cancel`
/// answers true before the end (checked between faces).
pub fn bake(bsp: &mut Bsp, collision: &Collision, lighting: &Lighting, previous: Option<&BakeCache>, cancel: &(dyn Fn() -> bool + Sync)) -> Option<Baked> {
    let planar: Vec<usize> = bsp.faces.iter().enumerate().filter(|(_, f)| f.kind == FaceKind::Polygon && f.vertex_count >= 3).map(|(i, _)| i).collect();
    let keys: Vec<u64> = planar.iter().map(|&f| face_key(bsp, f, lighting.sample)).collect();
    let previous = previous.filter(|p| p.lighting.suns == lighting.suns && p.lighting.ambient == lighting.ambient && p.lighting.minlight == lighting.minlight && p.lighting.sample == lighting.sample);
    let changed: Vec<&PointLight> = previous.map_or(Vec::new(), |p| {
        let gone = p.lighting.lights.iter().filter(|l| !lighting.lights.contains(l));
        gone.chain(lighting.lights.iter().filter(|l| !p.lighting.lights.contains(l))).collect()
    });
    let kept = |k: usize| -> Option<FaceLight> {
        let f = previous?.faces.get(&keys[k])?;
        (!changed.iter().any(|l| reaches(l, f.lo, f.hi))).then(|| FaceLight { face: planar[k], ..f.clone() })
    };
    let shared: &Bsp = bsp;
    // A light changed: what it reaches, roughly first.
    let rough_lighting = (!changed.is_empty()).then(|| Lighting { sample: lighting.sample * ROUGH, ..lighting.clone() });
    let light = |face: usize| match &rough_lighting {
        Some(rough) => light_face(shared, face, collision, rough).map(|f| FaceLight { rough: true, ..f }),
        None => light_face(shared, face, collision, lighting),
    };
    let threads = std::thread::available_parallelism().map_or(1, |n| n.get());
    let next = std::sync::atomic::AtomicUsize::new(0);
    let (mut lit, reused): (Vec<FaceLight>, usize) = std::thread::scope(|scope| {
        let workers: Vec<_> = (0..threads)
            .map(|_| {
                scope.spawn(|| {
                    let (mut out, mut reused) = (Vec::new(), 0);
                    loop {
                        let k = next.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                        if k >= planar.len() || cancel() {
                            break;
                        }
                        if let Some(f) = kept(k) {
                            reused += f.luxels.len();
                            out.push(f);
                        } else {
                            out.extend(light(planar[k]));
                        }
                    }
                    (out, reused)
                })
            })
            .collect();
        workers.into_iter().map(|w| w.join().unwrap_or_default()).fold((Vec::new(), 0), |(mut a, r), (b, s)| {
            a.extend(b);
            (a, r + s)
        })
    });
    if cancel() {
        return None;
    }
    // Vertex colours where no lightmap covers (patches, meshes).
    let mut covered = vec![false; shared.vertices.len()];
    for &f in &planar {
        let face = &shared.faces[f];
        for k in face.first_vertex..face.first_vertex + face.vertex_count {
            if let Some(c) = covered.get_mut(k as usize) {
                *c = true;
            }
        }
    }
    let colors: Vec<(usize, [u8; 4])> = shared
        .vertices
        .iter()
        .enumerate()
        .filter(|(i, _)| !covered[*i])
        .map(|(i, v)| {
            let [r, g, b] = bytes(lighting.at(collision, v.position, v.normal));
            (i, [r, g, b, 255])
        })
        .collect();
    for (i, c) in colors {
        bsp.vertices[i].color = c;
    }
    // Other geometry: a face missing from the earlier bake or gone from
    // it (faces made alike share one entry).
    let unique: std::collections::HashSet<u64> = keys.iter().copied().collect();
    let stale = lit.iter().any(|f| f.rough) || reused > 0 && previous.is_some_and(|p| p.faces.len() != unique.len() || unique.iter().any(|k| !p.faces.contains_key(k)));
    let mut cache = BakeCache { lighting: lighting.clone(), faces: std::collections::HashMap::new() };
    for (f, k) in lit.iter().filter_map(|f| Some((f, keys[planar.iter().position(|p| *p == f.face)?]))) {
        cache.faces.insert(k, f.clone());
    }
    // Into 128 by 128 pages, tallest first, in shelves.
    lit.sort_by(|a, b| b.size[1].cmp(&a.size[1]).then(a.face.cmp(&b.face)));
    let page = INTERNAL_LIGHTMAP_SIZE;
    let mut pages: Vec<Vec<u8>> = Vec::new();
    let (mut x, mut y, mut shelf) = (page, 0, 0);
    let mut count = 0;
    for f in &lit {
        let [w, h] = f.size;
        if x + w > page {
            (x, y) = (0, y + shelf);
            shelf = 0;
        }
        if pages.is_empty() || y + h > page {
            pages.push(vec![0; page * page * 3]);
            (x, y, shelf) = (0, 0, 0);
        }
        let target = pages.last_mut().expect("a page");
        for j in 0..h {
            for i in 0..w {
                let at = ((y + j) * page + x + i) * 3;
                target[at..at + 3].copy_from_slice(&bytes(f.luxels[j * w + i]));
            }
        }
        count += w * h;
        let face = &mut bsp.faces[f.face];
        face.lightmap = pages.len() as i32 - 1;
        for k in 0..face.vertex_count {
            let Some(v) = bsp.vertices.get_mut((face.first_vertex + k) as usize) else { continue };
            let (s, t) = ((v.position[f.axes.0] - f.min[0]) / f.sample, (v.position[f.axes.1] - f.min[1]) / f.sample);
            v.lightmap_coord = [(x as f32 + s + 0.5) / page as f32, (y as f32 + t + 0.5) / page as f32];
        }
        x += w;
        shelf = shelf.max(h);
    }
    bsp.lightmaps = pages;
    Some(Baked { luxels: count - reused, reused, stale, cache })
}

/// The last bake of each map loaded in this process, for the next load
/// of the same map; and the loads, counted.
static LAST: std::sync::Mutex<Option<(String, BakeCache)>> = std::sync::Mutex::new(None);
static LOADS: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
/// Tenths of a second the background bake waits first (the game being
/// built meanwhile wants the cores).
const REFINE_DELAY_STEPS: u32 = 10;
/// A full bake finished in the background for this load (its number).
static REFINED: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);

/// [`bake`] map `name`'s `bsp` from the last bake of the same map in
/// this process (instant for faces as they were). When faces were kept
/// whose shadows may be out of date, a full bake starts in the
/// background on a copy of the map before this bake
/// (`collision_for` making its collision); when it ends before another
/// load, [`take_refined`] says so and the next load of the map takes
/// all of it.
pub fn bake_map(name: &str, bsp: &mut Bsp, collision: &Collision, lighting: &Lighting, collision_for: fn(&Bsp) -> Collision) -> Baked {
    use std::sync::atomic::Ordering;
    let load = LOADS.fetch_add(1, Ordering::SeqCst) + 1;
    let previous = LAST.lock().ok().and_then(|l| l.as_ref().filter(|(n, _)| n == name).map(|(_, c)| c.clone()));
    let unlit = bsp.clone();
    let baked = bake(bsp, collision, lighting, previous.as_ref(), &|| false).expect("not cancelled");
    if let Ok(mut l) = LAST.lock() {
        *l = Some((name.to_string(), baked.cache.clone()));
    }
    if baked.stale {
        let (name, lighting) = (name.to_string(), lighting.clone());
        std::thread::spawn(move || {
            let newer = || LOADS.load(Ordering::SeqCst) != load;
            // After the game this load is for is built: the bake takes
            // every core.
            for _ in 0..REFINE_DELAY_STEPS {
                std::thread::sleep(std::time::Duration::from_millis(100));
                if newer() {
                    return;
                }
            }
            let mut bsp = unlit;
            let collision = collision_for(&bsp);
            if let Some(full) = bake(&mut bsp, &collision, &lighting, None, &newer) {
                let mut last = LAST.lock().unwrap_or_else(|e| e.into_inner());
                if !newer() {
                    *last = Some((name, full.cache));
                    REFINED.store(load, Ordering::SeqCst);
                }
            }
        });
    }
    baked
}

/// Whether a background bake finished for the latest load (once): load
/// the map again to show it.
pub fn take_refined() -> bool {
    use std::sync::atomic::Ordering;
    let latest = LOADS.load(Ordering::SeqCst);
    latest != 0 && REFINED.compare_exchange(latest, 0, Ordering::SeqCst, Ordering::SeqCst).is_ok()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::mapfile;

    fn info(name: &str) -> mapfile::TextureInfo {
        let (contents, flags) = mapfile::surface(name, &[]);
        mapfile::TextureInfo { contents, flags, size: [64.0, 64.0], drawn: true }
    }

    #[test]
    fn lights_and_shadows_reach_the_lightmaps() {
        // A floor, a wall standing on it, a light on one side of the wall.
        let text = format!(
            "{{\n\"classname\" \"worldspawn\"\n\"_ambient\" \"5\"\n{}{}}}\n{{\n\"classname\" \"light\"\n\"origin\" \"-64 0 64\"\n\"light\" \"300\"\n}}\n",
            mapfile::box_brush([-512.0, -512.0, -16.0], [512.0, 512.0, 0.0], "a/floor"),
            mapfile::box_brush([0.0, -512.0, 0.0], [16.0, 512.0, 256.0], "a/wall")
        );
        let mut bsp = mapfile::compile(&text, &mut info).unwrap();
        let world = crate::bsp::World::build(&bsp);
        let collision = Collision::new(&bsp, &world);
        let entities = crate::entities::parse(&bsp.entities);
        let lighting = Lighting::from_entities(&entities, Vec::new());
        assert!(lighting.is_lit());
        assert_eq!((lighting.lights.len(), lighting.ambient), (1, [5.0; 3]));
        // Under the light: 300 * 7500 / 64² ≈ 549, kept at 255; past the
        // wall: the ambient only.
        assert!(lighting.at(&collision, [-64.0, 0.0, 0.0], [0.0, 0.0, 1.0])[0] > 254.0);
        assert_eq!(lighting.at(&collision, [128.0, 0.0, 0.0], [0.0, 0.0, 1.0]), [5.0; 3]);
        // Far on the light's side, dimmer: 2250000 / (448² + 64²).
        let far = lighting.at(&collision, [-512.0, 0.0, 0.0], [0.0, 0.0, 1.0])[0];
        assert!((far - 5.0 - 2_250_000.0 / (448.0f32 * 448.0 + 64.5 * 64.5) * (64.5 / (448.0f32 * 448.0 + 64.5 * 64.5).sqrt())).abs() < 1.0, "{far}");
        let unlit = bsp.clone();
        let baked = bake(&mut bsp, &collision, &lighting, None, &|| false).unwrap();
        assert!(baked.luxels > 0 && baked.reused == 0 && !baked.stale && !bsp.lightmaps.is_empty());
        // Again from it: all kept, nothing stale; the light moved: the
        // faces it reaches lit again; cancelled: nothing.
        let again = bake(&mut unlit.clone(), &collision, &lighting, Some(&baked.cache), &|| false).unwrap();
        assert_eq!((again.luxels, again.reused, again.stale), (0, baked.luxels, false));
        // The same with two faces alike (a brush twice): not stale.
        let twice = text.replacen("\"_ambient\" \"5\"\n", &format!("\"_ambient\" \"5\"\n{}", mapfile::box_brush([0.0, -512.0, 0.0], [16.0, 512.0, 256.0], "a/wall")), 1);
        let twice = mapfile::compile(&twice, &mut info).unwrap();
        let first = bake(&mut twice.clone(), &collision, &lighting, None, &|| false).unwrap();
        assert!(!bake(&mut twice.clone(), &collision, &lighting, Some(&first.cache), &|| false).unwrap().stale);
        let mut moved = lighting.clone();
        moved.lights[0].origin = [-64.0, 0.0, 32.0];
        let relit = bake(&mut unlit.clone(), &collision, &moved, Some(&baked.cache), &|| false).unwrap();
        // Roughly, then: 16 times fewer luxels at most, and stale.
        assert!(relit.luxels > 0 && relit.luxels * 8 < baked.luxels && relit.stale);
        let full = bake(&mut unlit.clone(), &collision, &moved, None, &|| false).unwrap();
        assert!(!full.stale && full.luxels == baked.luxels);
        assert!(bake(&mut unlit.clone(), &collision, &lighting, None, &|| true).is_none());
        assert!(bsp.faces.iter().all(|f| f.lightmap >= 0));
        assert!(bsp.vertices.iter().all(|v| (0.0..=1.0).contains(&v.lightmap_coord[0]) && (0.0..=1.0).contains(&v.lightmap_coord[1])));
        // The floor's top: 1024 units at 16 a luxel, 66 luxels a side in
        // a page; lit under the light, dark past the wall.
        let top = bsp.faces.iter().position(|f| f.normal == [0.0, 0.0, 1.0] && bsp.vertices[f.first_vertex as usize].position[2] == 0.0).unwrap();
        let f = &bsp.faces[top];
        let page = &bsp.lightmaps[f.lightmap as usize];
        let v = bsp.vertices[f.first_vertex as usize..][..f.vertex_count as usize].iter().map(|v| v.lightmap_coord).fold([f32::MAX; 2], |a, c| [a[0].min(c[0]), a[1].min(c[1])]);
        let lux = |x: f32, y: f32| {
            let (i, j) = (((v[0] * 128.0 - 0.5) + (x + 512.0) / 16.0).round() as usize, ((v[1] * 128.0 - 0.5) + (y + 512.0) / 16.0).round() as usize);
            page[(j * 128 + i) * 3]
        };
        assert_eq!(lux(-64.0, 0.0), 255);
        assert_eq!(lux(256.0, 0.0), 5);
    }

    #[test]
    fn the_sun_lights_what_sees_the_sky() {
        let sun = Sun::from_shader([1.0, 0.5, 0.5, 100.0, 0.0, 90.0]);
        assert!((sun.direction[2] - 1.0).abs() < 1e-6 && sun.color == [1.0, 0.5, 0.5]);
        // A floor under a roof, the sky above the roof.
        let text = format!(
            "{{\n\"classname\" \"worldspawn\"\n{}{}{}}}\n",
            mapfile::box_brush([-512.0, -512.0, -16.0], [512.0, 512.0, 0.0], "a/floor"),
            mapfile::box_brush([-512.0, -512.0, 128.0], [0.0, 512.0, 144.0], "a/roof"),
            mapfile::box_brush([-512.0, -512.0, 1024.0], [512.0, 512.0, 1040.0], "common/skyportal")
        );
        let bsp = mapfile::compile(&text, &mut |name| {
            let mut i = info(name);
            if name.ends_with("skyportal") {
                i.flags |= SURF_SKY;
            }
            i
        })
        .unwrap();
        let world = crate::bsp::World::build(&bsp);
        let collision = Collision::new(&bsp, &world);
        let lighting = Lighting { suns: vec![sun], sample: 16.0, ..Default::default() };
        assert_eq!(lighting.at(&collision, [256.0, 0.0, 0.0], [0.0, 0.0, 1.0]), [100.0, 50.0, 50.0]);
        assert_eq!(lighting.at(&collision, [-256.0, 0.0, 0.0], [0.0, 0.0, 1.0]), [0.0; 3]);
    }
}
