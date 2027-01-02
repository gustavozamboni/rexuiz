//! A map loaded with everything a viewer needs, independent of any renderer.

use anyhow::{ensure, Context, Result};

use crate::bsp::{Bsp, Vertex, World, CONTENTS_SOLID, DEFAULT_GRID_SIZE};
use crate::collision::Collision;
use crate::md3::{self, Md3};
use crate::colormap::{self, Colormap};
use crate::skeletal::{self, Scene, SkeletalModel};
use std::collections::HashMap;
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
    /// Its relief and gloss, when asked for ([`ShaderLibrary::detail`]).
    pub detail: Detail,
    /// The light the surface gives off (`<image>_glow`), added to what it
    /// reflects: one for each of `frames`, else one for `image`. Empty when
    /// none has any.
    pub glows: Vec<Option<Image>>,
}

/// The images that light a surface in detail.
#[derive(Debug, Clone, Default)]
pub struct Detail {
    /// Normals, with the height in alpha.
    pub normal: Option<Image>,
    pub gloss: Option<Image>,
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
        let detail = if shaders.detail || shaders.reflections && info.as_ref().is_some_and(|i| i.reflection.is_some()) {
            let (normal, gloss) = image::load_detail(vfs, shaders, image_name);
            Detail { normal, gloss }
        } else {
            Detail::default()
        };
        let animated = info.as_ref().filter(|_| !frames.is_empty()).map(|i| i.anim_frames.as_slice());
        let mut glows: Vec<Option<Image>> = match animated {
            Some(names) => names.iter().map(|f| image::load_glow(vfs, shaders, f)).collect(),
            None if image.is_some() => vec![image::load_glow(vfs, shaders, image_name)],
            None => Vec::new(),
        };
        if glows.iter().all(Option::is_none) {
            glows.clear();
        }
        Self { name: name.to_string(), info, image, frames, detail, glows }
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
    /// Every second lightmap holds where the light of the one before it
    /// comes from (q3map2 `-deluxe`): see [`Map::light_directions`].
    pub deluxe: bool,
    /// Sky box sides in [`image::SKY_SUFFIXES`] order, if the map has one.
    pub sky_box: Option<Vec<Image>>,
    /// Solid brushes and curved surfaces, for traces.
    pub collision: Collision,
    /// The brush models (`*N`) neither drawn nor solid: those of entities
    /// not in a deathmatch, as the viewer's own game is, or all of them
    /// once a server tells which there are ([`Map::leave_to_server`]).
    pub absent: Vec<usize>,
}

/// Whether the map's lightmaps alternate with light directions in model
/// space, as DarkPlacesRM finds out (`Mod_Q3BSP_LoadLightmaps`): the
/// `deluxeMaps 1` key q3map2 writes, else an even count with only even
/// ones used, the second not black when it is the only other one.
fn deluxe_mapped(bsp: &Bsp, entities: &[Entity], lightmaps: &[Image]) -> bool {
    match entities.first().and_then(|e| e.float("deluxeMaps")) {
        Some(1.0) => return true,
        // In texture space (hmap2): not read.
        Some(2.0) => return false,
        _ => {}
    }
    let count = lightmaps.len() as i32;
    let used = || bsp.faces.iter().map(|f| f.lightmap).filter(|&l| l >= 0);
    if count == 0 || count % 2 != 0 || used().any(|l| l % 2 != 0 || l + 1 >= count) {
        return false;
    }
    used().max() != Some(0) || lightmaps[1].rgba.chunks_exact(4).any(|p| p[..3] != [0; 3])
}

/// The light direction `d` (a unit vector) as a model vertex carries it in
/// its `lightmap_coord`, unused otherwise: folded on an octahedron, in 2 to
/// 4, which no lightmap coordinate reaches. For the gloss.
pub fn light_coord(d: [f32; 3]) -> [f32; 2] {
    let sum = d[0].abs() + d[1].abs() + d[2].abs();
    if sum < 1e-6 {
        return [0.0; 2];
    }
    let (x, y) = (d[0] / sum, d[1] / sum);
    let sign = |v: f32| if v < 0.0 { -1.0 } else { 1.0 };
    let (x, y) = if d[2] < 0.0 { ((1.0 - y.abs()) * sign(x), (1.0 - x.abs()) * sign(y)) } else { (x, y) };
    [x + 3.0, y + 3.0]
}

/// A model to show for an entity, after placement.
#[derive(Debug, Clone, PartialEq)]
pub struct EntityModel {
    /// Index of the entity in [`Map::entities`].
    pub entity: usize,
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
/// `<model>.md3_0.skin` overrides the surface shaders, as in DarkPlacesRM.
/// A Quake 1 model (`IDPO`, whatever its extension) gives one part: see
/// [`load_mdl`].
pub fn load_model(vfs: &Vfs, shaders: &ShaderLibrary, path: &str) -> Result<Vec<ModelPart>> {
    load_model_skin(vfs, shaders, path, 0)
}

/// [`load_model`] with the entity's `skin` number: an MD3 then takes its
/// shaders from `<model>_<skin>.skin`, as DarkPlacesRM's
/// `Mod_BuildAliasSkinsFromSkinFiles`; without that file it keeps the
/// shaders inside the model. A Quake 1 model ignores it.
pub fn load_model_skin(vfs: &Vfs, shaders: &ShaderLibrary, path: &str, skin: usize) -> Result<Vec<ModelPart>> {
    load_model_frame(vfs, shaders, path, skin, 0)
}

/// An MD3, an IQM in its rest pose ([`crate::iqm`]) or an OBJ
/// ([`crate::obj`]): the engine tells the first two by their header, not
/// by their extension (the `newnex` DLC's `v_nex.md3` is an IQM), and an
/// OBJ by its `.obj` extension.
fn parse_md3_or_iqm(data: &[u8], path: &str) -> Result<Md3> {
    if crate::iqm::is_iqm(data) {
        crate::iqm::parse(data)
    } else if crate::obj::is_obj_name(path) {
        crate::obj::parse(data, path)
    } else {
        Md3::parse(data)
    }
}

/// [`load_model_skin`] in the MD3's pose `frame` (the entity's `frame`;
/// past the last one, the last). A Quake 1 model keeps its first pose.
pub fn load_model_frame(vfs: &Vfs, shaders: &ShaderLibrary, path: &str, skin: usize, frame: usize) -> Result<Vec<ModelPart>> {
    let data = vfs.read(path).with_context(|| format!("{path} not found"))?;
    if crate::mdl::is_mdl(&data) {
        return load_mdl(vfs, shaders, path, &data);
    }
    // A glTF drawn still: its first animation's pose `frame` (at
    // [`crate::gltf::FPS`]).
    if crate::gltf::is_gltf(&data) {
        let model = load_animated_model_skin(vfs, shaders, path, skin)?;
        let posed = model.pose(0, frame as f32 / crate::gltf::FPS);
        return Ok(model.parts.into_iter().zip(posed).map(|(part, vertices)| ModelPart { material: part.material, vertices, indices: part.indices }).collect());
    }
    let model = parse_md3_or_iqm(&data, path).with_context(|| format!("cannot parse {path}"))?;
    // `Mod_LoadSkinFiles`: the model's whole name, `models/x.md3_0.skin`.
    let skin_path = format!("{path}_{skin}.skin");
    let skin = vfs.read(&skin_path).map(|d| md3::parse_skin(&String::from_utf8_lossy(&d))).unwrap_or_default();

    let mut parts = Vec::new();
    for surface in &model.surfaces {
        let pose = frame.min(surface.positions.len().saturating_sub(1));
        let (Some(positions), Some(normals)) = (surface.positions.get(pose), surface.normals.get(pose)) else { continue };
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

/// A Quake 1 model's first pose as one part. Its texture is named
/// `<model>_0`, as in `Mod_IDP0_Load`: a shader or an image of that name
/// wins (`Mod_LoadTextureFromQ3Shader`), else the skin inside the file,
/// through the game's palette.
fn load_mdl(vfs: &Vfs, shaders: &ShaderLibrary, path: &str, data: &[u8]) -> Result<Vec<ModelPart>> {
    let model = crate::mdl::Mdl::parse(data).with_context(|| format!("cannot parse {path}"))?;
    let name = format!("{path}_0");
    let mut material = Material::load(vfs, shaders, &name, &name);
    if material.image.is_none() {
        let palette = crate::mdl::palette(vfs.read("gfx/palette.lmp").as_deref());
        material.image = model
            .skin
            .as_ref()
            .map(|skin| Image { width: skin.width, height: skin.height, rgba: std::sync::Arc::new(skin.to_rgba(&palette)), compressed: None });
    }
    let vertices = model
        .vertices
        .iter()
        .map(|v| Vertex { position: v.position, texcoord: v.texcoord, normal: v.normal, color: [255; 4], ..Default::default() })
        .collect();
    let indices = model.triangles.iter().flatten().copied().collect();
    Ok(vec![ModelPart { material, vertices, indices }])
}

/// One pose of a vertex-animated part: each vertex's position and
/// normal.
pub type Pose = Vec<([f32; 3], [f32; 3])>;

/// An MD3 or MDL model with all its poses, for vertex animation
/// (`Mod_MD3_AnimateVertices`, `Mod_MDL_AnimateVertices`).
pub struct VertexModel {
    /// The parts in the first pose, with their materials.
    pub parts: Vec<ModelPart>,
    /// `poses[part][pose]`: each vertex's position and normal.
    pub poses: Vec<Vec<Pose>>,
    /// Animations: the `<model>.framegroups` file when present
    /// (`Mod_FrameGroupify`), else the model's own: one scene per MD3
    /// frame at 10 fps, or an MDL's frames and groups. All loop.
    pub scenes: Vec<Scene>,
}

/// [`load_model_skin`] with every pose and scene, for animation.
pub fn load_vertex_model_skin(vfs: &Vfs, shaders: &ShaderLibrary, path: &str, skin: usize) -> Result<VertexModel> {
    let parts = load_model_skin(vfs, shaders, path, skin)?;
    let data = vfs.read(path).with_context(|| format!("{path} not found"))?;
    let (poses, own): (Vec<Vec<Pose>>, Vec<Scene>) = if crate::mdl::is_mdl(&data) {
        let model = crate::mdl::Mdl::parse(&data).with_context(|| format!("cannot parse {path}"))?;
        (vec![model.poses], model.scenes)
    } else {
        let model = parse_md3_or_iqm(&data, path).with_context(|| format!("cannot parse {path}"))?;
        // The surfaces [`load_model_frame`] keeps: those with poses.
        let poses = model
            .surfaces
            .iter()
            .filter(|s| !s.positions.is_empty() && !s.normals.is_empty())
            .map(|s| s.positions.iter().zip(&s.normals).map(|(p, n)| p.iter().copied().zip(n.iter().copied()).collect()).collect())
            .collect();
        let scenes = (0..model.frame_count).map(|i| Scene { first: i, count: 1, fps: 10.0, looped: true }).collect();
        (poses, scenes)
    };
    ensure!(poses.len() == parts.len(), "{path}: parts and poses differ");
    let pose_count = poses.iter().map(Vec::len).min().unwrap_or(0);
    let scenes = vfs
        .read(&format!("{path}.framegroups"))
        .map(|d| skeletal::parse_framegroups(&String::from_utf8_lossy(&d), pose_count))
        .filter(|groups| !groups.is_empty())
        .unwrap_or(own);
    Ok(VertexModel { parts, poses, scenes })
}

impl VertexModel {
    /// Each part's vertices for scenes blended by weight, `(scene,
    /// seconds played, weight)` (see [`skeletal::blend_scenes`]): the
    /// poses' positions and normals summed by weight, the normals made
    /// unit again (DarkPlacesRM's shaders normalize them).
    pub fn blend(&self, groups: &[(usize, f32, f32)]) -> Vec<Vec<Vertex>> {
        let mut blend = skeletal::blend_scenes(&self.scenes, groups);
        if blend.is_empty() {
            blend.push((0, 1.0));
        }
        self.parts
            .iter()
            .zip(&self.poses)
            .map(|(part, poses)| {
                let last = poses.len().saturating_sub(1);
                part.vertices
                    .iter()
                    .enumerate()
                    .map(|(i, v)| {
                        let (mut p, mut n) = ([0.0f32; 3], [0.0f32; 3]);
                        for &(pose, weight) in &blend {
                            let Some(&(pp, pn)) = poses.get(pose.min(last)).and_then(|pose| pose.get(i)) else { continue };
                            for k in 0..3 {
                                p[k] += pp[k] * weight;
                                n[k] += pn[k] * weight;
                            }
                        }
                        let length = (n[0] * n[0] + n[1] * n[1] + n[2] * n[2]).sqrt();
                        Vertex { position: p, normal: if length > 0.0 { n.map(|x| x / length) } else { v.normal }, ..*v }
                    })
                    .collect()
            })
            .collect()
    }
}

/// A skeletal (ZYM or DPM) model ready to pose, with one part per surface.
pub struct AnimatedModel {
    pub skeleton: SkeletalModel,
    /// Animations: the `<model>.framegroups` file when present, else the
    /// model's own scenes, as in DarkPlacesRM.
    pub scenes: Vec<Scene>,
    pub parts: Vec<AnimatedPart>,
}

pub struct AnimatedPart {
    pub material: Material,
    /// The model vertex behind each vertex of this part.
    pub vertex_ids: Vec<u32>,
    /// Triangles, indexing this part's vertices.
    pub indices: Vec<u32>,
    /// Team colour masks of the skin, `<image>_shirt` and `<image>_pants`.
    pub shirt: Option<Image>,
    pub pants: Option<Image>,
}

/// Load a ZYM or DPM model, its skin (`<model>_0.skin`) and framegroups.
pub fn load_animated_model(vfs: &Vfs, shaders: &ShaderLibrary, path: &str) -> Result<AnimatedModel> {
    load_animated_model_skin(vfs, shaders, path, 0)
}

/// How many skins a model has (`Mod_LoadSkinFiles`): its skin files
/// `<model>_0.skin`, `<model>_1.skin`... up to the first missing, and at
/// least 1, the shaders inside the model. The engine draws a skin number
/// past the last as skin 0.
pub fn skin_count(vfs: &Vfs, path: &str) -> usize {
    (0..).take_while(|n| vfs.read(&format!("{path}_{n}.skin")).is_some()).count().max(1)
}

/// [`load_animated_model`] with skin `skin` (`<model>_<skin>.skin`); a
/// missing skin file keeps the model's own shaders.
pub fn load_animated_model_skin(vfs: &Vfs, shaders: &ShaderLibrary, path: &str, skin: usize) -> Result<AnimatedModel> {
    let data = vfs.read(path).with_context(|| format!("{path} not found"))?;
    // A glTF reads its other files and brings its own images, used when
    // no shader or image of a material's name overrides them.
    let (skeleton, gltf_images) = if crate::gltf::is_gltf(&data) {
        let m = crate::gltf::parse(&data, path, &|name| vfs.read(name), true).with_context(|| format!("cannot parse {path}"))?;
        (m.skeleton, m.images)
    } else {
        (SkeletalModel::parse(&data).with_context(|| format!("cannot parse {path}"))?, HashMap::new())
    };
    let skin = vfs.read(&format!("{path}_{skin}.skin")).map(|d| md3::parse_skin(&String::from_utf8_lossy(&d))).unwrap_or_default();
    let scenes = vfs
        .read(&format!("{path}.framegroups"))
        .map(|d| skeletal::parse_framegroups(&String::from_utf8_lossy(&d), skeleton.pose_count))
        .filter(|groups| !groups.is_empty())
        .unwrap_or_else(|| skeleton.scenes.clone());
    let parts = skeleton
        .surfaces
        .iter()
        .map(|surface| {
            let image = skin
                .iter()
                .find(|(s, _)| s.eq_ignore_ascii_case(&surface.name))
                .map_or(surface.shader.clone(), |(_, image)| image.clone());
            let shader_name = image.rsplit_once('.').filter(|(_, ext)| !ext.contains('/')).map_or(image.as_str(), |(b, _)| b);
            let mut material = Material::load(vfs, shaders, shader_name, &image);
            if material.image.is_none() {
                material.image = gltf_images.get(&surface.shader).cloned();
            }
            let (shirt, pants) = colormap::load_masks(vfs, &image);
            // Renumber the vertices this surface uses.
            let mut local: HashMap<u32, u32> = HashMap::new();
            let mut vertex_ids = Vec::new();
            let indices = surface
                .triangles
                .iter()
                .flatten()
                .map(|&v| {
                    *local.entry(v).or_insert_with(|| {
                        vertex_ids.push(v);
                        vertex_ids.len() as u32 - 1
                    })
                })
                .collect();
            AnimatedPart { material, vertex_ids, indices, shirt, pants }
        })
        .collect();
    Ok(AnimatedModel { skeleton, scenes, parts })
}

impl AnimatedModel {
    /// Each part's vertices, in model space, for `scene` played for
    /// `seconds`. Normals are rebuilt from the posed triangles.
    pub fn pose(&self, scene: usize, seconds: f32) -> Vec<Vec<Vertex>> {
        self.pose_with_bones(scene, seconds).0
    }

    /// [`Self::pose`], with each bone's matrix in model space, to attach
    /// a model to a bone with [`attach`].
    pub fn pose_with_bones(&self, scene: usize, seconds: f32) -> (Vec<Vec<Vertex>>, Vec<[f32; 12]>) {
        let (a, b, lerp) = match self.scenes.get(scene) {
            Some(s) => skeletal::scene_frame(s, seconds),
            None => (0, 0, 0.0),
        };
        self.posed(self.skeleton.bone_matrices(a, b, lerp))
    }

    /// [`Self::pose_with_bones`] for scenes blended by weight, `(scene,
    /// seconds played, weight)`: see [`skeletal::blend_scenes`].
    pub fn blend_with_bones(&self, groups: &[(usize, f32, f32)]) -> (Vec<Vec<Vertex>>, Vec<[f32; 12]>) {
        self.posed(self.blended_bones(groups))
    }

    /// The bones' matrices alone of [`Self::blend_with_bones`], much
    /// quicker: for what hangs from a bone, or [`Self::skinned`] later.
    pub fn blended_bones(&self, groups: &[(usize, f32, f32)]) -> Vec<[f32; 12]> {
        let blend = skeletal::blend_scenes(&self.scenes, groups);
        if blend.is_empty() {
            let (a, b, lerp) = self.scenes.first().map_or((0, 0, 0.0), |s| skeletal::scene_frame(s, 0.0));
            return self.skeleton.bone_matrices(a, b, lerp);
        }
        self.skeleton.blended_bone_matrices(&blend)
    }

    /// The parts' vertices for bone matrices, and the matrices.
    fn posed(&self, bones: Vec<[f32; 12]>) -> (Vec<Vec<Vertex>>, Vec<[f32; 12]>) {
        (self.skinned(&bones, |v| v), bones)
    }

    /// The parts' vertices, in model space, for bone matrices, each passed
    /// through `finish` (to place it in the world, for example).
    pub fn skinned(&self, bones: &[[f32; 12]], finish: impl Fn(Vertex) -> Vertex) -> Vec<Vec<Vertex>> {
        let positions = self.skeleton.skin(bones);
        let mut normals = vec![[0.0f32; 3]; positions.len()];
        for triangle in self.skeleton.surfaces.iter().flat_map(|s| &s.triangles) {
            let [p0, p1, p2] = triangle.map(|i| positions[i as usize]);
            let (e1, e2) = (sub(p1, p0), sub(p2, p0));
            let n = [e1[1] * e2[2] - e1[2] * e2[1], e1[2] * e2[0] - e1[0] * e2[2], e1[0] * e2[1] - e1[1] * e2[0]];
            for &i in triangle {
                for k in 0..3 {
                    normals[i as usize][k] += n[k];
                }
            }
        }
        for n in &mut normals {
            let length = (n[0] * n[0] + n[1] * n[1] + n[2] * n[2]).sqrt();
            if length > 0.0 {
                *n = n.map(|x| x / length);
            }
        }
        self.parts
            .iter()
            .map(|part| {
                part.vertex_ids
                    .iter()
                    .map(|&v| {
                        finish(Vertex {
                            position: positions[v as usize],
                            normal: normals[v as usize],
                            texcoord: self.skeleton.texcoords[v as usize],
                            color: [255; 4],
                            ..Default::default()
                        })
                    })
                    .collect()
            })
            .collect()
    }

    /// The parts' materials with the shirt and pants of `colormap_number`
    /// baked in (see [`colormap::apply`]). Parts without masks keep theirs.
    pub fn colored_materials(&self, colors: &Colormap, colormap_number: u8) -> Vec<Material> {
        let (shirt, pants) = colors.colors(colormap_number);
        self.parts
            .iter()
            .map(|part| {
                let mut material = part.material.clone();
                if let Some(base) = &part.material.image {
                    if part.shirt.is_some() || part.pants.is_some() {
                        material.image = Some(colormap::apply(base, part.shirt.as_ref(), part.pants.as_ref(), shirt, pants));
                    }
                }
                material
            })
            .collect()
    }
}

/// `parts` moved by a bone matrix from [`AnimatedModel::pose_with_bones`],
/// as DarkPlacesRM's `setattachment` places a weapon in a hand bone with
/// no offset. The bone's rows are normalized for the normals.
pub fn attach(parts: &[ModelPart], bone: &[f32; 12]) -> Vec<Vec<Vertex>> {
    let row = |r: usize| [bone[r * 4], bone[r * 4 + 1], bone[r * 4 + 2]];
    let unit = |v: [f32; 3]| {
        let l = (v[0] * v[0] + v[1] * v[1] + v[2] * v[2]).sqrt();
        if l > 0.0 { v.map(|x| x / l) } else { v }
    };
    let dot = |a: [f32; 3], b: [f32; 3]| a[0] * b[0] + a[1] * b[1] + a[2] * b[2];
    parts
        .iter()
        .map(|part| {
            part.vertices
                .iter()
                .map(|v| Vertex {
                    position: std::array::from_fn(|r| dot(row(r), v.position) + bone[r * 4 + 3]),
                    normal: unit(std::array::from_fn(|r| dot(row(r), v.normal))),
                    ..*v
                })
                .collect()
        })
        .collect()
}

fn sub(a: [f32; 3], b: [f32; 3]) -> [f32; 3] {
    std::array::from_fn(|i| a[i] - b[i])
}

impl Map {
    /// The file `name` loads from: `maps/NAME.bsp`, or for a name ending
    /// in `.map` the map's source, `maps/NAME.map` or else `NAME.map` at
    /// the top of a game folder (a `.map` opened from anywhere, its
    /// folder mounted). `None` when there is none.
    pub fn source_name(vfs: &Vfs, name: &str) -> Option<String> {
        if let Some(stem) = name.strip_suffix(".map") {
            let stem = stem.trim_start_matches("maps/");
            return [format!("maps/{stem}.map"), format!("{stem}.map")].into_iter().find(|p| vfs.exists(p));
        }
        let path = format!("maps/{}.bsp", name.trim_start_matches("maps/").trim_end_matches(".bsp"));
        vfs.exists(&path).then_some(path)
    }

    /// Load map `name` (`maps/NAME.bsp`, see [`Map::source_name`]); a
    /// `.map` source is turned into a BSP without compiling
    /// ([`crate::mapfile::compile`]): no visibility, lightmaps baked at
    /// once from its lights ([`crate::lightbake`]) when it has any.
    pub fn load(vfs: &Vfs, shaders: &ShaderLibrary, name: &str) -> Result<Self> {
        let source = name.ends_with(".map");
        let path = Self::source_name(vfs, name).with_context(|| format!("{name} not found"))?;
        let name = name.trim_start_matches("maps/").trim_end_matches(".bsp").trim_end_matches(".map").to_string();
        let data = vfs.read(&path).with_context(|| format!("{path} not found"))?;
        let mut bsp = if source {
            let text = String::from_utf8_lossy(&data);
            crate::mapfile::compile(&text, &mut |texture| {
                let info = shaders.get(texture);
                let (contents, flags) = crate::mapfile::surface(texture, info.map_or(&[], |i| &i.surfaceparms));
                let size = image::load_for_shader(vfs, shaders, texture).map_or([64.0, 64.0], |i| [i.width as f32, i.height as f32]);
                let drawn = info.is_none_or(|i| !i.nodraw) && flags & 0x80 == 0;
                crate::mapfile::TextureInfo { contents, flags, size, drawn }
            })
            .with_context(|| format!("cannot read {path}"))?
        } else {
            Bsp::parse(&data).with_context(|| format!("cannot parse {path}"))?
        };
        let mut world = World::build(&bsp);
        let entities = entities::parse(&bsp.entities);
        let materials: Vec<Material> = bsp
            .shaders
            .iter()
            .map(|s| Material::load(vfs, shaders, &s.name, &s.name))
            .collect();
        let sky_box = Self::find_sky_box(vfs, &materials, &entities);
        let absent = Self::absent(&entities, "dm", false);
        let collision = Self::collision(&bsp, &world, &entities, &absent);
        // A `.map`: its own lights baked, roughly as the compiler would.
        if source {
            use crate::lightbake;
            let suns = bsp.shaders.iter().filter_map(|s| shaders.get(&s.name)?.sun).map(lightbake::Sun::from_shader).collect();
            let mut lighting = lightbake::Lighting::from_entities(&entities, suns);
            lighting.lights.extend(lightbake::surface_lights(&bsp, &|i| bsp.shaders.get(i).and_then(|s| shaders.get(&s.name)).map_or(0.0, |s| s.surface_light)));
            if lighting.is_lit() {
                let start = std::time::Instant::now();
                let baked = lightbake::bake_map(&name, &mut bsp, &collision, &lighting, Self::world_collision);
                world = World::build(&bsp);
                let refining = if baked.stale { ", refining in the background" } else { "" };
                println!("{name}: {} lights, {} suns, {} luxels baked ({} kept) in {} ms{refining}", lighting.lights.len(), lighting.suns.len(), baked.luxels, baked.reused, start.elapsed().as_millis());
            }
        }
        let lightmaps = image::load_lightmaps(vfs, &name, &bsp);
        let deluxe = deluxe_mapped(&bsp, &entities, &lightmaps);
        Ok(Self { name, bsp, world, entities, materials, lightmaps, deluxe, sky_box, collision, absent })
    }

    /// What blocks in the world: its brushes and curves, and the brush
    /// entities that never move, but the `absent` models.
    fn collision(bsp: &Bsp, world: &World, entities: &[Entity], absent: &[usize]) -> Collision {
        let mut collision = Collision::new(bsp, world);
        for entity in entities.iter().filter(|e| matches!(e.classname(), "func_wall" | "func_clientwall")) {
            if let Some(index) = entity.brush_model().filter(|i| !absent.contains(i)) {
                collision.add_model(bsp, index);
            }
        }
        collision
    }

    /// [`Map::collision`] from the BSP alone.
    fn world_collision(bsp: &Bsp) -> Collision {
        let entities = entities::parse(&bsp.entities);
        let absent = Self::absent(&entities, "dm", false);
        Self::collision(bsp, &World::build(bsp), &entities, &absent)
    }

    /// The brush models of the entities left out of games of type `game`.
    fn absent(entities: &[Entity], game: &str, teams: bool) -> Vec<usize> {
        entities.iter().filter(|e| !e.in_game_type(game, teams)).filter_map(Entity::brush_model).collect()
    }

    /// Leave every brush model to the server: as in DarkPlacesRM, whose
    /// map is the world model alone, walls, doors... are only there while
    /// the server sends an entity that shows them.
    pub fn leave_to_server(&mut self) {
        self.absent = (1..self.bsp.models.len()).collect();
        self.collision = Self::collision(&self.bsp, &self.world, &self.entities, &self.absent);
    }

    /// Take the faces of brush models `hidden` out of `visible`.
    pub fn hide_models(&self, hidden: impl IntoIterator<Item = usize>, visible: &mut [bool]) {
        for model in hidden.into_iter().filter_map(|i| self.bsp.models.get(i)) {
            if let (Ok(first), Ok(n)) = (usize::try_from(model.first_face), usize::try_from(model.face_count)) {
                visible.iter_mut().skip(first).take(n).for_each(|v| *v = false);
            }
        }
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
            .enumerate()
            .filter(|(_, e)| e.classname() != "misc_model")
            .filter_map(|(entity, e)| {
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
                    entity,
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
        self.place_vertices(parts.iter().map(|p| p.vertices.as_slice()), origin, yaw_degrees)
    }

    /// [`Map::place_model`] for bare vertex lists, such as posed frames of
    /// an [`AnimatedModel`].
    pub fn place_vertices<'a>(
        &self,
        parts: impl IntoIterator<Item = &'a [Vertex]>,
        origin: [f32; 3],
        yaw_degrees: f32,
    ) -> Vec<Vec<Vertex>> {
        let (sin, cos) = yaw_degrees.to_radians().sin_cos();
        self.place_vertices_axes(parts, origin, [[cos, sin, 0.0], [-sin, cos, 0.0], [0.0, 0.0, 1.0]], origin)
    }

    /// [`Map::place_vertices`] with any orientation: `axes` are where the
    /// model's x (forward), y (left) and z (up) go, lit by the light grid
    /// at `lit_at`.
    pub fn place_vertices_axes<'a>(
        &self,
        parts: impl IntoIterator<Item = &'a [Vertex]>,
        origin: [f32; 3],
        axes: [[f32; 3]; 3],
        lit_at: [f32; 3],
    ) -> Vec<Vec<Vertex>> {
        let rotate = |v: [f32; 3]| std::array::from_fn(|k| axes[0][k] * v[0] + axes[1][k] * v[1] + axes[2][k] * v[2]);
        let light = self.bsp.light_at(lit_at, self.grid_size());
        let coord = light.as_ref().map_or([0.0; 2], |l| light_coord(l.direction));
        parts
            .into_iter()
            .map(|part| {
                part.iter()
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
                            lightmap_coord: coord,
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn vertex_models_blend_their_poses() {
        let material = Material { name: "m".into(), info: None, image: None, frames: Vec::new(), detail: Default::default(), glows: Vec::new() };
        let vertex = Vertex { texcoord: [0.25, 0.5], ..Default::default() };
        let part = ModelPart { material, vertices: vec![vertex], indices: vec![0, 0, 0] };
        let pose = |x: f32, n: [f32; 3]| vec![([x, 0.0, 0.0], n)];
        let model = VertexModel {
            parts: vec![part],
            poses: vec![vec![pose(0.0, [1.0, 0.0, 0.0]), pose(10.0, [0.0, 1.0, 0.0]), pose(20.0, [0.0, 0.0, 1.0])]],
            scenes: vec![Scene { first: 0, count: 1, fps: 10.0, looped: true }, Scene { first: 1, count: 2, fps: 10.0, looped: true }],
        };
        // Scene 1 a quarter into its first pose, at half weight with
        // scene 0: 0.5 * 0 + 0.375 * 10 + 0.125 * 20.
        let v = &model.blend(&[(1, 0.025, 0.5), (0, 0.0, 0.5)])[0][0];
        assert!((v.position[0] - 6.25).abs() < 1e-5, "{v:?}");
        let l = (0.25f32 + 0.140625 + 0.015625).sqrt();
        assert!((v.normal[0] - 0.5 / l).abs() < 1e-5 && (v.normal[2] - 0.125 / l).abs() < 1e-5, "{v:?}");
        assert_eq!(v.texcoord, [0.25, 0.5]);
        // No weight: the first pose.
        assert_eq!(model.blend(&[])[0][0].position, [0.0; 3]);
    }

    #[test]
    #[ignore = "needs ~/Rexuiz/data"]
    fn the_games_animated_models_load() {
        let mut vfs = Vfs::new();
        vfs.mount_game_dir(&std::path::PathBuf::from(std::env::var("HOME").unwrap()).join("Rexuiz/data")).unwrap();
        let shaders = ShaderLibrary::load(&vfs);
        for (name, scenes) in [("models/ctf/flag_blue.md3", 121), ("models/turrets/ewheel-base2.md3", 5), ("models/runematch/curse.mdl", 2)] {
            let m = load_vertex_model_skin(&vfs, &shaders, name, 0).unwrap();
            println!("{name}: {} parts, {} poses, {} scenes", m.parts.len(), m.poses[0].len(), m.scenes.len());
            if scenes > 0 {
                assert_eq!(m.scenes.len(), scenes);
            }
            let moved = m.blend(&[(m.scenes.len() / 2, 0.05, 1.0)]);
            assert!(moved.iter().flatten().zip(m.parts.iter().flat_map(|p| &p.vertices)).any(|(a, b)| a.position != b.position));
        }
    }

    #[test]
    fn attach_moves_a_part_into_the_bone() {
        let material = Material { name: "w".into(), info: None, image: None, frames: Vec::new(), detail: Default::default(), glows: Vec::new() };
        let vertex = Vertex { position: [1.0, 0.0, 0.0], normal: [1.0, 0.0, 0.0], ..Default::default() };
        let part = ModelPart { material, vertices: vec![vertex], indices: vec![0, 0, 0] };
        // A bone turned 90° about z, at (10, 20, 30), twice as long: the
        // position scales with it, the normal stays a unit vector.
        let bone = [0.0, -2.0, 0.0, 10.0, 2.0, 0.0, 0.0, 20.0, 0.0, 0.0, 2.0, 30.0];
        let moved = &attach(&[part], &bone)[0][0];
        assert_eq!(moved.position, [10.0, 22.0, 30.0]);
        assert_eq!(moved.normal, [0.0, 1.0, 0.0]);
    }
}
