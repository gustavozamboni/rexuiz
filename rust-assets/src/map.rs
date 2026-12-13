//! A map loaded with everything a viewer needs, independent of any renderer.

use anyhow::{Context, Result};

use crate::bsp::{Bsp, Vertex, World, CONTENTS_SOLID, DEFAULT_GRID_SIZE};
use crate::collision::Collision;
use crate::md3::{self, Md3};
use crate::entities::{self, Entity};
use crate::image::{self, Image};
use crate::shader::{ShaderInfo, ShaderLibrary};
use crate::vfs::Vfs;

/// What to draw for one BSP shader.
#[derive(Debug, Clone)]
pub struct Material {
    pub name: String,
    pub info: Option<ShaderInfo>,
    /// `None` when no image was found; draw a placeholder.
    pub image: Option<Image>,
    /// Every `animMap` frame when the shader animates, else empty. A frame
    /// that fails to load is replaced by `image`.
    pub frames: Vec<Image>,
}

impl Material {
    /// Build a material and load its images.
    pub fn load(vfs: &Vfs, shaders: &ShaderLibrary, name: &str, image_name: &str) -> Self {
        let info = shaders.get(name).cloned();
        let image = image::load_for_shader(vfs, shaders, image_name);
        let frames = match (&info, &image) {
            (Some(info), Some(first)) if info.anim_frames.len() > 1 => info
                .anim_frames
                .iter()
                .map(|f| image::load(vfs, f).unwrap_or_else(|| first.clone()))
                .collect(),
            _ => Vec::new(),
        };
        Self { name: name.to_string(), info, image, frames }
    }
}

impl Material {
    /// Surfaces that are never drawn: `nodraw`, tool textures and skies,
    /// which are drawn by a separate sky pass.
    pub fn hidden(&self) -> bool {
        let lower = self.name.to_ascii_lowercase();
        self.info.as_ref().is_some_and(|i| i.nodraw || i.sky)
            || lower == "noshader"
            || ["textures/common/", "common/"].iter().any(|p| lower.starts_with(p))
    }

    pub fn is_sky(&self) -> bool {
        self.info.as_ref().is_some_and(|i| i.sky)
    }
}

pub struct Map {
    /// Name without directory or extension, such as `accident`.
    pub name: String,
    pub bsp: Bsp,
    pub world: World,
    pub entities: Vec<Entity>,
    pub materials: Vec<Material>,
    pub lightmaps: Vec<Image>,
    /// Sky box sides in [`image::SKY_SUFFIXES`] order, if the map has one.
    pub sky_box: Option<Vec<Image>>,
    /// Solid brushes and curved surfaces, for traces.
    pub collision: Collision,
}

/// A model to show for an entity, after placement.
#[derive(Debug, Clone, PartialEq)]
pub struct EntityModel {
    pub path: String,
    /// Position in Quake units.
    pub origin: [f32; 3],
    /// Yaw from the map, in degrees. Ignored while the model spins.
    pub yaw: f32,
    /// The game spins this model at 100 degrees per second.
    pub spins: bool,
}

/// One textured part of a model, in model space (frame 0).
#[derive(Debug, Clone)]
pub struct ModelPart {
    pub material: Material,
    pub vertices: Vec<Vertex>,
    pub indices: Vec<u32>,
}

/// Load the first frame of an MD3 model with its textures. A skin file
/// `<model>_0.skin` overrides the surface shaders, as in DarkPlacesRM.
pub fn load_model(vfs: &Vfs, shaders: &ShaderLibrary, path: &str) -> Result<Vec<ModelPart>> {
    let data = vfs.read(path).with_context(|| format!("{path} not found"))?;
    let model = Md3::parse(&data).with_context(|| format!("cannot parse {path}"))?;
    let skin_path = format!("{}_0.skin", path.trim_end_matches(".md3"));
    let skin = vfs.read(&skin_path).map(|d| md3::parse_skin(&String::from_utf8_lossy(&d))).unwrap_or_default();

    let mut parts = Vec::new();
    for surface in &model.surfaces {
        let (Some(positions), Some(normals)) = (surface.positions.first(), surface.normals.first()) else { continue };
        let name = skin
            .iter()
            .find(|(s, _)| s.eq_ignore_ascii_case(&surface.name))
            .map_or(surface.shader.clone(), |(_, image)| image.clone());
        let shader_name = name.rsplit_once('.').filter(|(_, ext)| !ext.contains('/')).map_or(name.as_str(), |(b, _)| b);
        let material = Material::load(vfs, shaders, shader_name, &name);
        let vertices = positions
            .iter()
            .zip(normals)
            .zip(&surface.texcoords)
            .map(|((p, n), t)| Vertex { position: *p, texcoord: *t, normal: *n, color: [255; 4], ..Default::default() })
            .collect();
        let indices = surface.triangles.iter().flatten().copied().collect();
        parts.push(ModelPart { material, vertices, indices });
    }
    Ok(parts)
}

impl Map {
    pub fn load(vfs: &Vfs, shaders: &ShaderLibrary, name: &str) -> Result<Self> {
        let name = name.trim_start_matches("maps/").trim_end_matches(".bsp").to_string();
        let path = format!("maps/{name}.bsp");
        let data = vfs.read(&path).with_context(|| format!("{path} not found"))?;
        let bsp = Bsp::parse(&data).with_context(|| format!("cannot parse {path}"))?;
        let world = World::build(&bsp);
        let entities = entities::parse(&bsp.entities);
        let materials: Vec<Material> = bsp
            .shaders
            .iter()
            .map(|s| Material::load(vfs, shaders, &s.name, &s.name))
            .collect();
        let lightmaps = image::load_lightmaps(vfs, &name, &bsp);
        let sky_box = Self::find_sky_box(vfs, &materials, &entities);
        let mut collision = Collision::new(&bsp, &world);
        // Brush entities that never move block like the world.
        for entity in entities.iter().filter(|e| matches!(e.classname(), "func_wall" | "func_clientwall")) {
            if let Some(index) = entity.get("model").and_then(|m| m.strip_prefix('*')).and_then(|m| m.parse().ok()) {
                collision.add_model(&bsp, index);
            }
        }
        Ok(Self { name, bsp, world, entities, materials, lightmaps, sky_box, collision })
    }

    /// The sky box named by the first sky shader with `skyparms`, else by a
    /// worldspawn `sky` key (looked up under `env/`).
    fn find_sky_box(vfs: &Vfs, materials: &[Material], entities: &[Entity]) -> Option<Vec<Image>> {
        let from_shader = materials.iter().filter_map(|m| m.info.as_ref()?.sky_box.as_deref());
        let from_world = entities
            .iter()
            .find(|e| e.classname() == "worldspawn")
            .and_then(|e| e.get("sky").or_else(|| e.get("skyname")))
            .map(|s| format!("env/{s}"));
        from_shader
            .map(str::to_string)
            .chain(from_world)
            .find_map(|base| image::load_sky_box(vfs, &base))
    }

    /// Models shown by entities: a `model` key naming an MD3 file, or an
    /// item or weapon class. Models already compiled into the BSP
    /// (`misc_model`) are left out.
    ///
    /// Items are placed like `item_start` and `item_drop_to_floor` do: unless
    /// `spawnflags` bit 1 is set, the origin moves up 1 unit, then the item's
    /// box falls up to 4096 units onto the first solid brush or curve.
    pub fn entity_models(&self) -> Vec<EntityModel> {
        self.entities
            .iter()
            .filter(|e| e.classname() != "misc_model")
            .filter_map(|e| {
                let class = e.classname();
                let keyed = e.get("model").filter(|m| m.to_ascii_lowercase().ends_with(".md3")).map(str::to_string);
                let is_item = keyed.is_none();
                let path = keyed.or_else(|| crate::items::model_for(class))?;
                let mut origin = e.vec3("origin")?;
                let spawnflags = e.float("spawnflags").unwrap_or(0.0) as i32;
                if is_item && spawnflags & 1 == 0 {
                    origin[2] += 1.0;
                    let end = [origin[0], origin[1], origin[2] - 4096.0];
                    let maxs = [16.0, 16.0, crate::items::box_height(class)];
                    // An item that starts in a wall stays where it is.
                    let t = self.collision.trace(origin, end, [-16.0, -16.0, 0.0], maxs, CONTENTS_SOLID);
                    if !t.start_solid {
                        origin = t.end;
                    }
                }
                Some(EntityModel {
                    path,
                    origin,
                    yaw: e.float("angle").unwrap_or(0.0),
                    spins: is_item && crate::items::spins(class),
                })
            })
            .collect()
    }

    /// Light grid spacing from the worldspawn `gridsize` key, or the default.
    pub fn grid_size(&self) -> [f32; 3] {
        self.entities
            .iter()
            .find(|e| e.classname() == "worldspawn")
            .and_then(|e| e.vec3("gridsize"))
            .filter(|g| g.iter().all(|&v| v > 0.0))
            .unwrap_or(DEFAULT_GRID_SIZE)
    }

    /// Vertices of each model part placed at `origin`, turned by
    /// `yaw_degrees` around Z, with the light grid baked into vertex colors:
    /// ambient plus directed light by the angle between the normal and the
    /// light. Without grid data the model is lit at half intensity, which
    /// shows at full brightness after the usual x2 overbright. Parts keep
    /// their order and indices, so materials can be shared between copies.
    pub fn place_model(&self, parts: &[ModelPart], origin: [f32; 3], yaw_degrees: f32) -> Vec<Vec<Vertex>> {
        let (sin, cos) = yaw_degrees.to_radians().sin_cos();
        let rotate = |v: [f32; 3]| [v[0] * cos - v[1] * sin, v[0] * sin + v[1] * cos, v[2]];
        let light = self.bsp.light_at(origin, self.grid_size());
        parts
            .iter()
            .map(|part| {
                part.vertices
                    .iter()
                    .map(|v| {
                        let normal = rotate(v.normal);
                        let color: [f32; 3] = match light {
                            Some(l) => {
                                let d = normal.iter().zip(&l.direction).map(|(a, b)| a * b).sum::<f32>().max(0.0);
                                std::array::from_fn(|k| l.ambient[k] + l.directed[k] * d)
                            }
                            None => [0.5; 3],
                        };
                        let p = rotate(v.position);
                        let channel = |c: f32| (c.clamp(0.0, 1.0) * 255.0) as u8;
                        Vertex {
                            position: std::array::from_fn(|k| p[k] + origin[k]),
                            normal,
                            color: [channel(color[0]), channel(color[1]), channel(color[2]), 255],
                            ..*v
                        }
                    })
                    .collect()
            })
            .collect()
    }

    /// First player spawn: its origin in Quake units and yaw in degrees.
    pub fn spawn_point(&self) -> Option<([f32; 3], f32)> {
        self.entities
            .iter()
            .find(|e| e.classname().starts_with("info_player_"))
            .and_then(|e| Some((e.vec3("origin")?, e.float("angle").unwrap_or(0.0))))
    }
}
