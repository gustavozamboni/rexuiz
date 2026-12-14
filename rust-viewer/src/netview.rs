//! Drawing the entities a server sends (`svc_entities`): each precached
//! model gets a pool of copies in the renderer, and each frame the active
//! entities take copies of their model, placed as `CL_UpdateNetworkEntity`
//! places them.
//!
//! Entities are drawn at their smoothed places ([`crate::lerp`]).
//! Approximations for now, against DarkPlacesRM: skin 0, no player colours,
//! no blended or skeletal animation from `E5_COMPLEXANIMATION` (the
//! entity's `frame` picks the scene), no sprites and no model effects.

use crate::entframe::{Entities, NetEntity};
use glam::Vec3;
use rexuiz_assets::bsp::Vertex;
use rexuiz_assets::{load_animated_model, load_model, AnimatedModel, Map, ModelPart, ShaderLibrary, Vfs};
use std::collections::HashMap;

/// Copies per model at least, and at most.
const MIN_POOL: usize = 4;
const MAX_POOL: usize = 64;

/// `EF_NODRAW`: the entity is sent but not drawn.
const EF_NODRAW: u32 = 16;

enum Shape {
    /// A model with one pose (MD3, MDL), in model space.
    Static(Vec<Vec<Vertex>>),
    /// A skeletal model (ZYM, DPM), posed by scene.
    Animated(Box<AnimatedModel>),
}

struct NetModel {
    shape: Shape,
    /// The first copy's number among all the renderer's copies.
    first: usize,
    pool: usize,
}

/// The models of a server's precache list that loaded, by model index
/// (`cl.model_precache`, from 1), and when each entity's frame started.
pub struct NetModels {
    models: Vec<Option<NetModel>>,
    /// Entity number to its frame and the clock when that frame began.
    started: HashMap<u32, (u32, f32)>,
}

/// Where a copy goes this frame: its number, and its origin and bounds
/// when shown (`None`: hidden).
pub type Placement = (usize, Option<(Vec3, Vec3, Vec3)>);

/// The copies a model needs: twice the entities that use it when the
/// game is joined, within [`MIN_POOL`] and [`MAX_POOL`].
pub fn pool_size(users: usize) -> usize {
    (users * 2).clamp(MIN_POOL, MAX_POOL)
}

/// The brush model number of a model name (`*N`), if it is one.
pub fn brush_model(name: &str) -> Option<usize> {
    name.strip_prefix('*')?.parse().ok()
}

/// The pitch, yaw and roll that place an entity's model: an alias model's
/// pitch is reversed (`CL_UpdateNetworkEntity`; every model loaded here is
/// one), and the axes are forward, left, up, as for the game's debris.
pub fn axes(angles: [f32; 3]) -> [[f32; 3]; 3] {
    let (f, r, u) = crate::portals::angle_vectors(Vec3::new(-angles[0], angles[1], angles[2]));
    [f.into(), (-r).into(), u.into()]
}

impl NetModels {
    /// Load each model of `names` (the server's model list; index 1 is
    /// `names[0]`, the map), adding a pool of copies of it to `models`
    /// after the copies already there. Brush models and models that fail
    /// to load are left out, with a message for the latter.
    pub fn load(
        vfs: &Vfs,
        shaders: &ShaderLibrary,
        names: &[String],
        entities: &Entities,
        models: &mut Vec<crate::render::PlacedModel>,
    ) -> Self {
        let mut users: HashMap<u32, usize> = HashMap::new();
        for e in entities.values().filter(|e| e.active) {
            *users.entry(e.model).or_default() += 1;
        }
        let mut out = Vec::with_capacity(names.len() + 1);
        out.push(None);
        for (i, name) in names.iter().enumerate() {
            let index = i as u32 + 1;
            let lower = name.to_ascii_lowercase();
            let loaded = if name.starts_with('*') || lower.ends_with(".bsp") || lower.ends_with(".spr") || lower.ends_with(".spr32") || name.is_empty() {
                None
            } else if lower.ends_with(".zym") || lower.ends_with(".dpm") {
                match load_animated_model(vfs, shaders, name) {
                    Ok(m) => {
                        let base = m.pose(0, 0.0);
                        let parts: Vec<ModelPart> = m
                            .parts
                            .iter()
                            .zip(&base)
                            .map(|(p, v)| ModelPart { material: p.material.clone(), vertices: v.clone(), indices: p.indices.clone() })
                            .collect();
                        Some((Shape::Animated(Box::new(m)), parts, base))
                    }
                    Err(e) => {
                        eprintln!("{e:#}");
                        None
                    }
                }
            } else {
                match load_model(vfs, shaders, name) {
                    Ok(parts) => {
                        let base: Vec<Vec<Vertex>> = parts.iter().map(|p| p.vertices.clone()).collect();
                        Some((Shape::Static(base.clone()), parts, base))
                    }
                    Err(e) => {
                        eprintln!("{e:#}");
                        None
                    }
                }
            };
            out.push(loaded.map(|(shape, parts, base)| {
                let pool = pool_size(users.get(&index).copied().unwrap_or(0));
                let first = models.iter().map(|m| m.instances.len()).sum::<usize>();
                let instances = (0..pool)
                    .map(|_| crate::render::Instance { origin: [0.0; 3], spins: false, parts: base.clone() })
                    .collect();
                models.push(crate::render::PlacedModel { parts, instances });
                NetModel { shape, first, pool }
            }));
        }
        Self { models: out, started: HashMap::new() }
    }

    /// How many models loaded.
    pub fn loaded(&self) -> usize {
        self.models.iter().flatten().count()
    }

    /// Place the drawn entities, all but `view_entity` (seen from
    /// inside), on copies of their models, at `clock` seconds. Returns
    /// every copy's placement: the caller shows the placed ones and hides
    /// the rest. An entity past its model's pool is not drawn.
    pub fn place(
        &mut self,
        state: &crate::client::ParseState,
        view_entity: u32,
        map: &Map,
        clock: f32,
        mut update: impl FnMut(usize, &[Vec<Vertex>]),
    ) -> Vec<Placement> {
        let entities = &state.entities;
        let mut used = vec![0usize; self.models.len()];
        let mut out = Vec::new();
        let mut numbers: Vec<u32> = entities.iter().filter(|(n, e)| **n != view_entity && drawn(e)).map(|(n, _)| *n).collect();
        numbers.sort_unstable();
        self.started.retain(|n, _| entities.get(n).is_some_and(|e| e.active));
        for n in numbers {
            let e = &entities[&n];
            let index = e.model as usize;
            let Some(Some(model)) = self.models.get(index) else { continue };
            if used[index] >= model.pool {
                continue;
            }
            let copy = model.first + used[index];
            used[index] += 1;
            let posed;
            let parts: &[Vec<Vertex>] = match &model.shape {
                Shape::Static(base) => base,
                Shape::Animated(m) => {
                    let start = self.started.entry(n).or_insert((e.frame, clock));
                    if start.0 != e.frame {
                        *start = (e.frame, clock);
                    }
                    posed = m.pose(e.frame as usize, clock - start.1);
                    &posed
                }
            };
            let (origin, angles) = state.placed(n).unwrap_or((e.origin, e.angles));
            let placed = place_entity(map, parts, e, origin, angles);
            let mut lo = Vec3::from(origin);
            let mut hi = lo;
            for v in placed.iter().flatten() {
                lo = lo.min(Vec3::from(v.position));
                hi = hi.max(Vec3::from(v.position));
            }
            update(copy, &placed);
            out.push((copy, Some((Vec3::from(origin), lo, hi))));
        }
        for (index, model) in self.models.iter().enumerate() {
            if let Some(model) = model {
                for copy in model.first + used[index]..model.first + model.pool {
                    out.push((copy, None));
                }
            }
        }
        out
    }
}

/// Whether an entity is drawn at all: active, with a model, not
/// `EF_NODRAW`, not fully transparent.
fn drawn(e: &NetEntity) -> bool {
    e.active && e.model != 0 && e.effects & EF_NODRAW == 0 && e.alpha > 0
}

/// An entity's model vertices in the world: scaled (`scale` in 16ths),
/// turned by `angles`, moved to `origin` and lit there, with its alpha.
fn place_entity(map: &Map, parts: &[Vec<Vertex>], e: &NetEntity, origin: [f32; 3], angles: [f32; 3]) -> Vec<Vec<Vertex>> {
    let scale = e.scale as f32 / 16.0;
    let scaled: Vec<Vec<Vertex>>;
    let parts = if e.scale == 16 {
        parts
    } else {
        scaled = parts
            .iter()
            .map(|p| p.iter().map(|v| Vertex { position: v.position.map(|c| c * scale), ..*v }).collect())
            .collect();
        &scaled
    };
    let mut placed = map.place_vertices_axes(parts.iter().map(Vec::as_slice), origin, axes(angles), origin);
    if e.alpha < 255 {
        for v in placed.iter_mut().flatten() {
            v.color[3] = e.alpha as u8;
        }
    }
    placed
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pools_brush_models_and_axes() {
        assert_eq!((pool_size(0), pool_size(5), pool_size(100)), (4, 10, 64));
        assert_eq!((brush_model("*12"), brush_model("models/a.md3"), brush_model("*")), (Some(12), None, None));
        // Yaw 90 turns the model's forward to +Y; the alias pitch turns
        // its nose up for a positive pitch.
        let [f, l, u] = axes([0.0, 90.0, 0.0]);
        assert!(f[0].abs() < 1e-6 && (f[1] - 1.0).abs() < 1e-6 && (l[0] + 1.0).abs() < 1e-6 && (u[2] - 1.0).abs() < 1e-6);
        let [f, ..] = axes([30.0, 0.0, 0.0]);
        assert!(f[2] > 0.0);
    }

    #[test]
    fn hidden_entities_are_not_drawn() {
        let base = NetEntity { active: true, model: 3, ..NetEntity::default() };
        assert!(drawn(&base));
        assert!(!drawn(&NetEntity { active: false, ..base.clone() }));
        assert!(!drawn(&NetEntity { model: 0, ..base.clone() }));
        assert!(!drawn(&NetEntity { effects: EF_NODRAW, ..base.clone() }));
        assert!(!drawn(&NetEntity { alpha: 0, ..base }));
    }
}
