//! Drawing the entities a server sends (`svc_entities`): each precached
//! model gets a pool of copies in the renderer, and each frame the active
//! entities take copies of their model, placed as `CL_UpdateNetworkEntity`
//! places them.
//!
//! Entities are drawn at their smoothed places ([`crate::lerp`]), in
//! their skin and their player's colours. The renderer bakes the colours
//! into the textures and keeps the models it started with, so a model
//! with skins or colour masks gets [`VARIANTS`] sets of copies, each
//! wearing one look at a time and retextured when a look it does not
//! wear is needed: more looks than that at once draw with another's.
//! Approximations for now, against DarkPlacesRM: no animation from
//! `E5_COMPLEXANIMATION`, no MD3 tags and no model effects.

use crate::client::Score;
use crate::entframe::{Entities, NetEntity};
use glam::{Affine3A, Mat3, Vec3};
use rexuiz_assets::bsp::Vertex;
use rexuiz_assets::colormap::{self, Colormap};
use rexuiz_assets::image::Image;
use rexuiz_assets::map::Material;
use rexuiz_assets::shader::{Blend, ShaderInfo};
use rexuiz_assets::{load_animated_model_skin, load_model_skin, load_vertex_model_skin, skin_count, AnimatedModel, Map, ModelPart, ShaderLibrary, VertexModel, Vfs};
use rayon::prelude::*;

use crate::flags::{Back, Flag};
use crate::marks::{Mark, Style};
use crate::painter::Paint;
use std::collections::HashMap;

/// Copies per model at least, and at most.
const MIN_POOL: usize = 4;
const MAX_POOL: usize = 64;

/// `EF_NODRAW`: the entity is sent but not drawn.
const EF_NODRAW: u32 = 16;
/// `RENDER_COLORMAPPED`: the entity's `colormap` holds the colours
/// themselves (shirt × 16 + pants), not a player slot.
pub const RENDER_COLORMAPPED: i32 = 32;

/// `RENDER_VIEWMODEL`, `RENDER_EXTERIORMODEL`.
pub const RENDER_VIEWMODEL: i32 = 4;
pub const RENDER_EXTERIORMODEL: i32 = 8;

/// `EF_FULLBRIGHT`: the entity is not lit (no `RENDER_LIGHT`), drawn at
/// its textures' own brightness; the game's items have it.
const EF_FULLBRIGHT: u32 = 512;
/// `EF_BLUE`: Rexuiz's strength powerup (`powerup_strength_player_effects`).
const EF_BLUE: u32 = 64;
/// `EF_RED`: Rexuiz's shield powerup (`powerup_invincible_player_effects`).
const EF_RED: u32 = 128;

/// The vertex colour of an unlit model: models draw at `colour ×
/// overbright` (`world.wgsl`), so 1 at the default overbright factor 2
/// (`O` changes the factor, and this brightness with it).
const FULLBRIGHT_COLOR: u8 = 128;
/// `CL_UpdateNetworkEntity`'s recursion limit for attachments.
const RECURSION_LIMIT: usize = 32;

/// The margin on a model's reach seen so far ([`NetModels::reach`]):
/// other animations stretch further (an arm thrown out, a death fall).
const REACH_MARGIN: f32 = 1.5;
/// Units added to that reach, for small models whose pose moves a lot.
const REACH_SLACK: f32 = 32.0;

/// `cl_lerpanim_maxdelta_server` and `cl_lerpanim_maxdelta_framegroups`
/// (both 0.1 s): the longest a frame change blends.
const LERPANIM_MAXDELTA: f64 = 0.1;

/// An entity's `framegroupblend[0..2]` (`CL_UpdateNetworkEntity` for an
/// entity without `RENDER_COMPLEXANIMATION`): its frame (scene) and when
/// it began, then the frame before. A new entity starts with both the
/// same, so nothing blends (DarkPlacesRM blends from frame 0 there).
#[derive(Debug, Clone, Copy, PartialEq)]
struct FrameGroups {
    frame: [u32; 2],
    start: [f64; 2],
}

impl FrameGroups {
    fn new(frame: u32, time: f64) -> Self {
        Self { frame: [frame; 2], start: [time; 2] }
    }

    /// A frame seen at `time`: a new one begins a blend from the last.
    fn see(&mut self, frame: u32, time: f64) {
        if frame != self.frame[0] {
            self.frame = [frame, self.frame[0]];
            self.start = [time, self.start[0]];
        }
    }

    /// The two groups as `(scene, seconds played, weight)` at `time`.
    /// The new frame fades in over the time between the last two
    /// changes, at most [`LERPANIM_MAXDELTA`] but at least one network
    /// frame (`interval`, `cl.mtime[0] - cl.mtime[1]`).
    fn blend(&self, time: f64, interval: f64) -> [(usize, f32, f32); 2] {
        let lerp = if self.start[0] > self.start[1] {
            let delta = LERPANIM_MAXDELTA.max(interval);
            ((time - self.start[0]) / (self.start[0] - self.start[1]).min(delta)).clamp(0.0, 1.0)
        } else {
            1.0
        };
        [
            (self.frame[0] as usize, (time - self.start[0]) as f32, lerp as f32),
            (self.frame[1] as usize, (time - self.start[1]) as f32, (1.0 - lerp) as f32),
        ]
    }
}

/// A skeletal entity's bones this frame: their matrices (3×4, rows, in
/// model space).
type Bones = Vec<[f32; 12]>;

/// A copy placed in the world: its vertices by part, and the box around
/// them and its origin.
struct Ready {
    parts: Vec<Vec<Vertex>>,
    lo: Vec3,
    hi: Vec3,
}

impl Ready {
    fn new(parts: Vec<Vec<Vertex>>, origin: Vec3) -> Self {
        let (mut lo, mut hi) = (origin, origin);
        for v in parts.iter().flatten() {
            lo = lo.min(Vec3::from(v.position));
            hi = hi.max(Vec3::from(v.position));
        }
        Self { parts, lo, hi }
    }
}

/// A bone's 3×4 row matrix as an affine transform.
pub fn bone_matrix(b: &[f32; 12]) -> Affine3A {
    Affine3A::from_mat3_translation(
        Mat3::from_cols(Vec3::new(b[0], b[4], b[8]), Vec3::new(b[1], b[5], b[9]), Vec3::new(b[2], b[6], b[10])),
        Vec3::new(b[3], b[7], b[11]),
    )
}

/// `Matrix4x4_CreateFromQuakeEntity`: an entity's own place, its scale in
/// 16ths, an alias model's pitch reversed.
/// An entity's scale (`scale` in sixteenths), at least 1/16 so that a
/// reach divided by it stays finite.
fn scale_of(e: &NetEntity) -> f32 {
    e.scale.max(1) as f32 / 16.0
}

fn local_matrix(origin: [f32; 3], angles: [f32; 3], scale: i32, alias: bool) -> Affine3A {
    let angles = if alias { angles } else { [-angles[0], angles[1], angles[2]] };
    let [f, l, u] = axes(angles).map(Vec3::from);
    let s = scale as f32 / 16.0;
    Affine3A::from_mat3_translation(Mat3::from_cols(f * s, l * s, u * s), Vec3::from(origin))
}

/// Sets of copies of a model with skins or colours, each in one look.
pub const VARIANTS: usize = 8;
/// Copies in each of those sets.
const VARIANT_POOL: usize = 2;
/// The sets [`NetModels::grow`] adds at a time to a model with looks.
const GROWN_SETS: usize = 4;

/// What a copy wears: a skin number (below the model's skin count), and
/// the colours (shirt × 16 + pants) when the model has colour masks and
/// the entity has colours; `None` adds no colour, as colormap -1.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub struct Look {
    pub skin: usize,
    pub colors: Option<u8>,
}

/// One part of one skin: its image and colour masks.
struct SkinPart {
    image: Option<Image>,
    shirt: Option<Image>,
    pants: Option<Image>,
}

/// A set of copies of a model in the renderer, wearing `look`.
struct Variant {
    /// The renderer's model number.
    model: usize,
    /// The first copy's number among all the renderer's copies.
    first: usize,
    pool: usize,
    look: Look,
    /// The ghost set: its materials alpha blended, for entities with an
    /// alpha (`g_ghost_items`' items taken, an invisible player), in the
    /// first skin without colours; the others are opaque.
    ghost: bool,
}

enum Shape {
    /// A model with one pose (MD3, MDL), in model space.
    Static(Vec<Vec<Vertex>>),
    /// An MD3 or MDL with several poses, blended by scene.
    Vertex(Box<VertexModel>),
    /// A skeletal model (ZYM, DPM), posed by scene.
    Animated(Box<AnimatedModel>),
    /// A sprite: one part per frame, placed facing the view each frame.
    Sprite(SpriteShape),
}

/// A sprite's frames and scenes (`mspriteframe_t`, `animscene_t`).
struct SpriteShape {
    /// `SPR_*`.
    orientation: i32,
    /// Each frame's `left`, `right`, `down` and `up` in units.
    frames: Vec<[f32; 4]>,
    /// Each scene's first frame, frame count and seconds per frame.
    scenes: Vec<(usize, usize, f32)>,
}

/// The view: the entity it is from (`cl.viewentity`, not drawn) and
/// where it is with its axes, for sprites.
#[derive(Debug, Clone, Copy)]
pub struct View {
    pub entity: u32,
    pub origin: Vec3,
    pub forward: Vec3,
    pub left: Vec3,
    pub up: Vec3,
    /// Third person (`chase_active 1`): your own body and what hangs from
    /// it (`RENDER_EXTERIORMODEL`) are drawn, as `R_CanSeeBox`'s caller
    /// lets them be in chase view.
    pub chase: bool,
}

impl View {
    /// The view from `entity` at `origin` looking along `pitch` (radians,
    /// up positive) and `yaw` (radians), with no roll.
    pub fn new(entity: u32, origin: Vec3, pitch: f32, yaw: f32) -> Self {
        let forward = Vec3::new(yaw.cos() * pitch.cos(), yaw.sin() * pitch.cos(), pitch.sin());
        let left = Vec3::new(-yaw.sin(), yaw.cos(), 0.0);
        Self { entity, origin, forward, left, up: forward.cross(left), chase: false }
    }
}

/// Whether an entity with render `flags` is drawn in the world: never the
/// first-person weapon (`RENDER_VIEWMODEL`); your own body and what hangs
/// from it (`RENDER_EXTERIORMODEL`) only in third person (`chase`).
fn shown_in_world(flags: i32, chase: bool) -> bool {
    let hidden = if chase { RENDER_VIEWMODEL } else { RENDER_VIEWMODEL | RENDER_EXTERIORMODEL };
    flags & hidden == 0
}

/// `spritetexcoord2f` for the corners `R_CalcSprite_Vertex3f` makes.
const SPRITE_TEXCOORDS: [[f32; 2]; 4] = [[0.0, 1.0], [0.0, 0.0], [1.0, 0.0], [1.0, 1.0]];

/// A sprite file as a model: one part per frame, a quad with the frame's
/// image, blended (or additive for a Half-Life additive sprite) and
/// full bright.
fn load_sprite(vfs: &Vfs, name: &str) -> Result<(SpriteShape, Vec<ModelPart>), String> {
    let data = vfs.read(name).ok_or_else(|| format!("{name}: not found"))?;
    let palette = rexuiz_assets::mdl::palette(vfs.read("gfx/palette.lmp").as_deref());
    let sprite = rexuiz_assets::sprite::parse(&data, &palette).ok_or_else(|| format!("{name}: not a sprite"))?;
    let blend = if sprite.additive { Blend::Additive } else { Blend::Alpha };
    let mut frames = Vec::new();
    let mut parts = Vec::new();
    let mut scenes = Vec::new();
    for scene in &sprite.scenes {
        scenes.push((frames.len(), scene.frames.len(), scene.interval));
        for f in &scene.frames {
            let (x, y) = (f.origin[0] as f32, f.origin[1] as f32);
            frames.push([x, x + f.image.width as f32, y - f.image.height as f32, y]);
            let info = ShaderInfo { name: format!("{name}_{}", parts.len()), blend, two_sided: true, ..Default::default() };
            let vertices = SPRITE_TEXCOORDS
                .iter()
                .map(|&texcoord| Vertex { position: [0.0; 3], texcoord, lightmap_coord: [0.0; 2], normal: [0.0, 0.0, 1.0], color: [255; 4] })
                .collect();
            parts.push(ModelPart {
                material: Material { name: info.name.clone(), info: Some(info), image: Some(f.image.clone()), frames: Vec::new(), detail: Default::default() },
                vertices,
                indices: vec![0, 1, 2, 0, 2, 3],
            });
        }
    }
    Ok((SpriteShape { orientation: sprite.orientation, frames, scenes }, parts))
}

impl SpriteShape {
    /// `R_Model_Sprite_Draw_TransparentCallback`'s quad for an entity at
    /// `m` seen from `view`, `t` seconds into scene `scene`: only that
    /// frame's part has area, the others collapse to the origin. The
    /// origin is nudged one unit toward the view; `alpha` is 0..=255.
    /// Not ported: the label and overhead kinds (drawn as
    /// `SPR_VP_PARALLEL`) and lit sprites (`!` in the name).
    fn place(&self, m: Affine3A, scale: f32, view: &View, scene: usize, t: f32, alpha: u8) -> Vec<Vec<Vertex>> {
        let org = Vec3::from(m.translation) - view.forward;
        let (left, up) = match self.orientation {
            rexuiz_assets::sprite::VP_PARALLEL_UPRIGHT => (Vec3::new(-view.forward.y, view.forward.x, 0.0) * scale, Vec3::Z * scale),
            rexuiz_assets::sprite::FACING_UPRIGHT => (Vec3::new(org.y - view.origin.y, -(org.x - view.origin.x), 0.0).normalize_or_zero() * scale, Vec3::Z * scale),
            rexuiz_assets::sprite::ORIENTED => (Vec3::from(m.matrix3.y_axis), Vec3::from(m.matrix3.z_axis)),
            rexuiz_assets::sprite::VP_PARALLEL_ORIENTED => {
                let (l, u) = (Vec3::from(m.matrix3.y_axis), Vec3::from(m.matrix3.z_axis));
                (view.forward * l.x + view.left * l.y + view.up * l.z, view.forward * u.x + view.left * u.y + view.up * u.z)
            }
            _ => (view.left * scale, view.up * scale),
        };
        // `CL_UpdateNetworkEntity`: a frame past the last shows scene 0.
        let (first, count, interval) = self.scenes.get(scene).copied().unwrap_or(self.scenes[0]);
        let current = first + ((t.max(0.0) / interval) as usize) % count.max(1);
        (0..self.frames.len())
            .map(|i| {
                let [l, r, d, u] = self.frames[i];
                // `R_CalcSprite_Vertex3f`'s corners.
                let corners = [(r, d), (r, u), (l, u), (l, d)];
                corners
                    .iter()
                    .zip(SPRITE_TEXCOORDS)
                    .map(|(&(x, y), texcoord)| Vertex {
                        position: if i == current { (org + left * x + up * y).into() } else { org.into() },
                        texcoord,
                        lightmap_coord: [0.0; 2],
                        normal: (-view.forward).into(),
                        color: [255, 255, 255, alpha],
                    })
                    .collect()
            })
            .collect()
    }
}

struct NetModel {
    shape: Shape,
    variants: Vec<Variant>,
    /// Each skin's parts, in the model's part order.
    skins: Vec<Vec<SkinPart>>,
    /// Some part has a colour mask.
    colored: bool,
    /// The auras' copies ([`glow_part`]), in runs: the renderer's model,
    /// the first copy's number and how many; empty for the models
    /// without colour masks. [`NetModels::grow`] adds runs.
    glow: Vec<(usize, usize, usize)>,
    /// An MD3's tags, by frame, for what hangs from them (`setattachment`
    /// on a tag: a car's wheels); `None` for other models, whose bones
    /// come from their pose.
    md3_tags: Option<rexuiz_assets::tags::TagModel>,
    /// Each part's shader turns it toward the viewer (`deformVertexes
    /// autosprite`): the laser's core, which maps scale up into flames.
    autosprite: Vec<bool>,
}

impl NetModel {
    /// The `k`th aura copy, counting through the runs.
    fn glow_copy(&self, mut k: usize) -> Option<usize> {
        for &(_, first, count) in &self.glow {
            if k < count {
                return Some(first + k);
            }
            k -= count;
        }
        None
    }

    /// Whether the model shows looks (colours or skins) and so has
    /// several sets, rather than one set of copies all alike.
    fn has_looks(&self) -> bool {
        self.colored || self.skins.len() > 1
    }

    /// The copies of its opaque sets.
    fn opaque_copies(&self) -> usize {
        self.variants.iter().filter(|v| !v.ghost).map(|v| v.pool).sum()
    }
}

impl NetModel {
    /// The look of entity `e` on this model: its skin (skin 0 past the
    /// last, as `R_GetCurrentTexture`), and its colours when the model
    /// has masks (`CL_UpdateNetworkEntity`): from `colormap` itself with
    /// `RENDER_COLORMAPPED`, else from player slot `colormap` (from 1).
    fn look(&self, e: &NetEntity, scores: &[Score]) -> Look {
        let skin = usize::try_from(e.skin).ok().filter(|&s| s < self.skins.len()).unwrap_or(0);
        let colors = if !self.colored {
            None
        } else if e.flags & RENDER_COLORMAPPED != 0 {
            Some((e.colormap & 255) as u8)
        } else {
            usize::try_from(e.colormap).ok().filter(|&c| c > 0).and_then(|c| scores.get(c - 1)).map(|p| p.colors)
        };
        Look { skin, colors }
    }

    /// The images of `look`, by part.
    fn images(&self, look: Look, palette: Option<&Colormap>) -> Vec<Option<Paint>> {
        self.skins[look.skin]
            .iter()
            .map(|part| {
                let base = part.image.clone()?;
                let colors = look.colors.zip(palette).filter(|_| part.shirt.is_some() || part.pants.is_some()).map(|(c, palette)| palette.colors(c));
                Some(Paint { base, shirt: part.shirt.clone(), pants: part.pants.clone(), colors })
            })
            .collect()
    }
}

/// A part of a model to draw with another image from now on: the
/// renderer's model number, the part, the image.
pub type Retexture = (usize, usize, Paint);

/// The models of a server's precache list that loaded, by model index
/// (`cl.model_precache`, from 1), and each entity's animation.
pub struct NetModels {
    models: Vec<Option<NetModel>>,
    /// The models' names, by index (0: none).
    names: Vec<String>,
    /// The players' colours (`gfx/colormap_palette.lmp`), if found.
    palette: Option<Colormap>,
    /// Entity number to its frame groups.
    started: HashMap<u32, FrameGroups>,
    /// The models that ran short of copies (an entity not drawn, or drawn
    /// in another's look), for [`NetModels::grow`].
    short: std::collections::BTreeSet<usize>,
    /// What each copy of a still model holds in the renderer's vertex
    /// buffer, by copy number ([`StillPlaced`]); emptied when the
    /// renderer is built again ([`NetModels::renderer_rebuilt`]).
    still: HashMap<usize, StillPlaced>,
    /// The farthest any vertex of each model went from its entity's
    /// origin (a cube's half side) at scale 1, by model index, for
    /// culling the models before posing them.
    reaches: HashMap<usize, f32>,
    /// What each step of the last [`NetModels::place`] took, for the frame
    /// profile.
    pub times: Vec<(&'static str, std::time::Duration)>,
    /// The players to mark with icons, as of the last [`Self::place`].
    pub marks: Vec<Mark>,
    /// The flags on their backs, likewise.
    pub flags: Vec<Flag>,
    /// Where each model's goes, by model index, found when first needed.
    backs: HashMap<usize, Option<Back>>,
}

/// What decides a still model's placed vertices: the model, the
/// entity's matrix, `EF_FULLBRIGHT` and its alpha (the light comes from
/// the map at the matrix's origin).
#[derive(Clone, Copy, PartialEq)]
struct StillKey {
    model: usize,
    matrix: Affine3A,
    fullbright: bool,
    alpha: i32,
}

impl StillKey {
    fn new(model: usize, matrix: Affine3A, e: &NetEntity) -> Self {
        Self { model, matrix, fullbright: e.effects & EF_FULLBRIGHT != 0, alpha: e.alpha }
    }
}

/// A still model's copy as last uploaded: its key, its placed vertices
/// (for the auras) and its bounds.
struct StillPlaced {
    key: StillKey,
    placed: Vec<Vec<Vertex>>,
    lo: Vec3,
    hi: Vec3,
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
    /// A new renderer (the graphics applied, a new GPU surface) starts
    /// every copy in the default look, as [`NetModels::load`] built it:
    /// forget the looks given since, so the next frame gives them again
    /// (players dark in the default skin and no colours otherwise).
    /// Its vertex buffer holds the models' own vertices again: the still
    /// models are placed and uploaded again too.
    pub fn renderer_rebuilt(&mut self) {
        self.still.clear();
        for model in self.models.iter_mut().flatten() {
            for variant in &mut model.variants {
                variant.look = Look::default();
            }
        }
    }

    /// How far the vertices of `e`'s model reach from its origin, at its
    /// scale,
    /// with a margin for poses not seen yet: [`REACH_MARGIN`] times the
    /// largest seen plus [`REACH_SLACK`] units; infinite before it was
    /// placed once.
    fn reach(&self, e: &NetEntity) -> f32 {
        self.reaches.get(&(e.model as usize)).map_or(f32::INFINITY, |r| r * scale_of(e) * REACH_MARGIN + REACH_SLACK)
    }

    /// Whether some model ran short of copies since the last
    /// [`NetModels::grow`].
    pub fn short_of_copies(&self) -> bool {
        !self.short.is_empty()
    }

    /// Add copies to the models that ran short, appended to `models`
    /// (after every copy there, so no copy's number changes), with their
    /// auras: a model with looks gets [`GROWN_SETS`] more sets of
    /// [`VARIANT_POOL`], one without as many copies as it has, up to
    /// [`MAX_POOL`] opaque copies a model. Returns the copies added; the
    /// caller builds the renderer again for them to be drawn. A coop map
    /// with many monsters of one kind, or a full server's players on one
    /// model, would otherwise leave some undrawn or in others' colours.
    ///
    /// `sources` gets, for each model appended, the one it copies.
    pub fn grow(&mut self, models: &mut Vec<crate::render::PlacedModel>, sources: &mut Vec<usize>) -> usize {
        let mut added = 0;
        for index in std::mem::take(&mut self.short) {
            let Some(Some(model)) = self.models.get_mut(index) else { continue };
            let have = model.opaque_copies();
            let Some(source) = model.variants.iter().find(|v| !v.ghost).map(|v| v.model) else { continue };
            let room = MAX_POOL.saturating_sub(have);
            let sets: Vec<usize> = if model.has_looks() {
                vec![VARIANT_POOL; (room / VARIANT_POOL).min(GROWN_SETS)]
            } else {
                Some(have.min(room)).filter(|&n| n > 0).into_iter().collect()
            };
            let parts = models[source].parts.clone();
            let base = models[source].instances[0].parts.clone();
            let copies = |n: usize| (0..n).map(|_| crate::render::Instance { origin: [0.0; 3], spins: false, parts: base.clone() }).collect();
            for &pool in &sets {
                let first = models.iter().map(|m| m.instances.len()).sum::<usize>();
                models.push(crate::render::PlacedModel { parts: parts.clone(), instances: copies(pool) });
                sources.push(source);
                model.variants.push(Variant { model: models.len() - 1, first, pool, look: Look::default(), ghost: false });
                added += pool;
            }
            let new: usize = sets.iter().sum();
            if new > 0
                && let Some(&(glow_model, _, _)) = model.glow.first()
            {
                let first = models.iter().map(|m| m.instances.len()).sum::<usize>();
                let glow_parts = models[glow_model].parts.clone();
                models.push(crate::render::PlacedModel { parts: glow_parts, instances: copies(new * AURA_RINGS) });
                sources.push(glow_model);
                model.glow.push((models.len() - 1, first, new * AURA_RINGS));
                added += new * AURA_RINGS;
            }
        }
        added
    }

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
            let loaded = if name.starts_with('*') || lower.ends_with(".bsp") || name.is_empty() {
                None
            } else if lower.ends_with(".spr") || lower.ends_with(".spr32") {
                match load_sprite(vfs, name) {
                    Ok((shape, parts)) => {
                        let base: Vec<Vec<Vertex>> = parts.iter().map(|p| p.vertices.clone()).collect();
                        let skins = vec![parts.iter().map(|p| SkinPart { image: p.material.image.clone(), shirt: None, pants: None }).collect()];
                        Some((Shape::Sprite(shape), parts, base, skins))
                    }
                    Err(e) => {
                        eprintln!("{e}");
                        None
                    }
                }
            } else if lower.ends_with(".zym")
                || lower.ends_with(".dpm")
                || lower.ends_with(".gltf")
                // An IQM with a skeleton or a binary glTF, whatever its
                // extension.
                || vfs.read_head(name, rexuiz_assets::iqm::HEADER_SIZE).is_some_and(|d| rexuiz_assets::iqm::is_animated(&d) || d.starts_with(b"glTF"))
            {
                match load_animated_model_skin(vfs, shaders, name, 0) {
                    Ok(m) => {
                        let base = m.pose(0, 0.0);
                        let parts: Vec<ModelPart> = m
                            .parts
                            .iter()
                            .zip(&base)
                            .map(|(p, v)| ModelPart { material: p.material.clone(), vertices: v.clone(), indices: p.indices.clone() })
                            .collect();
                        let skin = |m: &AnimatedModel| {
                            m.parts
                                .iter()
                                .map(|p| SkinPart { image: p.material.image.clone(), shirt: p.shirt.clone(), pants: p.pants.clone() })
                                .collect::<Vec<_>>()
                        };
                        let mut skins = vec![skin(&m)];
                        for n in 1..skin_count(vfs, name) {
                            match load_animated_model_skin(vfs, shaders, name, n) {
                                Ok(other) => skins.push(skin(&other)),
                                Err(_) => break,
                            }
                        }
                        Some((Shape::Animated(Box::new(m)), parts, base, skins))
                    }
                    Err(e) => {
                        eprintln!("{e:#}");
                        None
                    }
                }
            } else {
                match load_vertex_model_skin(vfs, shaders, name, 0) {
                    Ok(model) => {
                        let parts = model.parts.clone();
                        let base: Vec<Vec<Vertex>> = parts.iter().map(|p| p.vertices.clone()).collect();
                        let skin = |parts: &[ModelPart]| {
                            parts
                                .iter()
                                .map(|p| {
                                    let (shirt, pants) = colormap::load_masks(vfs, &p.material.name);
                                    SkinPart { image: p.material.image.clone(), shirt, pants }
                                })
                                .collect::<Vec<_>>()
                        };
                        let mut skins = vec![skin(&parts)];
                        for n in 1..skin_count(vfs, name) {
                            match load_model_skin(vfs, shaders, name, n) {
                                Ok(other) if other.len() == parts.len() => skins.push(skin(&other)),
                                _ => break,
                            }
                        }
                        let animated = model.poses.iter().any(|p| p.len() > 1);
                        let shape = if animated { Shape::Vertex(Box::new(model)) } else { Shape::Static(base.clone()) };
                        Some((shape, parts, base, skins))
                    }
                    Err(e) => {
                        eprintln!("{e:#}");
                        None
                    }
                }
            };
            out.push(loaded.map(|(shape, parts, base, skins)| {
                let colored = skins.iter().flatten().any(|p| p.shirt.is_some() || p.pants.is_some());
                // One set of copies, unless the model has looks to switch.
                let (count, pool) = if colored || skins.len() > 1 {
                    (VARIANTS, VARIANT_POOL)
                } else {
                    (1, pool_size(users.get(&index).copied().unwrap_or(0)))
                };
                let variants = (0..count)
                    .map(|_| {
                        let first = models.iter().map(|m| m.instances.len()).sum::<usize>();
                        let instances = (0..pool)
                            .map(|_| crate::render::Instance { origin: [0.0; 3], spins: false, parts: base.clone() })
                            .collect();
                        models.push(crate::render::PlacedModel { parts: parts.clone(), instances });
                        Variant { model: models.len() - 1, first, pool, look: Look::default(), ghost: false }
                    })
                    .collect::<Vec<_>>();
                // Sprites blend already.
                let mut variants = variants;
                if !matches!(shape, Shape::Sprite(_)) {
                    let first = models.iter().map(|m| m.instances.len()).sum::<usize>();
                    let ghost_pool = pool;
                    let instances = (0..ghost_pool).map(|_| crate::render::Instance { origin: [0.0; 3], spins: false, parts: base.clone() }).collect();
                    let blended = parts.iter().cloned().map(blended_part).collect();
                    models.push(crate::render::PlacedModel { parts: blended, instances });
                    variants.push(Variant { model: models.len() - 1, first, pool: ghost_pool, look: Look::default(), ghost: true });
                }
                // The auras' copies: [`AURA_RINGS`] for every copy of the
                // model in any look, so that every player drawn can glow.
                // Only for the models with colour masks, as players' are
                // (the bodies and torsos `rs_armor` names, the weapons
                // they hold): a coop map's monsters and props would fill
                // the vertex buffer for nothing.
                let glow = (colored && !matches!(shape, Shape::Sprite(_))).then(|| {
                    let first = models.iter().map(|m| m.instances.len()).sum::<usize>();
                    let glow_pool = count * pool * AURA_RINGS;
                    let instances = (0..glow_pool).map(|_| crate::render::Instance { origin: [0.0; 3], spins: false, parts: base.clone() }).collect();
                    models.push(crate::render::PlacedModel { parts: parts.iter().cloned().map(glow_part).collect(), instances });
                    (models.len() - 1, first, glow_pool)
                });
                let md3_tags = vfs.read(name).filter(|d| d.starts_with(b"IDP3")).and_then(|d| rexuiz_assets::tags::TagModel::parse(&d, None));
                let autosprite = parts.iter().map(|p| p.material.info.as_ref().is_some_and(|i| i.autosprite)).collect();
                NetModel { shape, variants, skins, colored, glow: glow.into_iter().collect(), md3_tags, autosprite }
            }));
        }
        Self { models: out, names: std::iter::once(String::new()).chain(names.iter().cloned()).collect(), palette: Colormap::load(vfs), started: HashMap::new(), short: Default::default(), still: HashMap::new(), reaches: HashMap::new(), times: Vec::new(), marks: Vec::new(), flags: Vec::new(), backs: HashMap::new() }
    }

    /// The models with skins or colour masks: their index and skins, and
    /// whether they take colours.
    pub fn with_looks(&self) -> Vec<String> {
        self.models
            .iter()
            .enumerate()
            .filter_map(|(i, m)| {
                let m = m.as_ref()?;
                (m.variants.len() > 1).then(|| format!("{} ({} skins{})", self.names[i], m.skins.len(), if m.colored { ", colours" } else { "" }))
            })
            .collect()
    }

    /// No models: places entities without poses or alias pitch, for
    /// reports.
    pub fn none() -> Self {
        Self { models: Vec::new(), names: Vec::new(), palette: None, started: HashMap::new(), short: Default::default(), still: HashMap::new(), reaches: HashMap::new(), times: Vec::new(), marks: Vec::new(), flags: Vec::new(), backs: HashMap::new() }
    }

    /// Where entity `n` stands in the world ([`Self::world`], without
    /// bones).
    pub fn world_origin(&self, n: u32, state: &crate::client::ParseState) -> Option<Vec3> {
        self.world(n, state, 0, &HashMap::new(), RECURSION_LIMIT).map(|(m, _)| Vec3::from(m.translation))
    }

    /// Whether entity `n` is drawn in the world when the view follows
    /// `view_entity` ([`Self::world`]'s flags, without bones); `None`
    /// when it is not placed at all.
    pub fn drawn_in_world(&self, n: u32, state: &crate::client::ParseState, view_entity: u32) -> Option<bool> {
        self.world(n, state, view_entity, &HashMap::new(), RECURSION_LIMIT).map(|(_, f)| f & (RENDER_VIEWMODEL | RENDER_EXTERIORMODEL) == 0)
    }

    /// How many models loaded.
    pub fn loaded(&self) -> usize {
        self.models.iter().flatten().count()
    }

    /// Place the drawn entities, all but `view_entity` (seen from
    /// inside) unless the view is in third person ([`View::chase`]), on copies of their models in their looks (`scores`: the
    /// player slots their colours come from), at the client's time
    /// (`cl.time`, which animations play by). Returns
    /// every copy's placement, the caller showing the placed ones and
    /// hiding the rest, and the parts to retexture for a set of copies
    /// that changed looks. An entity past its model's copies is not drawn.
    /// Players get auras ([`auras`]): for the shield and strength from
    /// their effects (any server), for megahealth from `mega` and for
    /// armour from `armor` (a Rust server's `rs_mega` and `rs_armor`).
    pub fn place(
        &mut self,
        state: &crate::client::ParseState,
        scores: &[Score],
        view: &View,
        map: &Map,
        carried: &Carried,
        in_sight: &dyn Fn(Vec3, f32) -> bool,
        update: impl Fn(usize, &[Vec<Vertex>]) + Sync,
    ) -> (Vec<Placement>, Vec<Retexture>) {
        let mut mark = std::time::Instant::now();
        let mut times = Vec::new();
        let mut part = |name: &'static str| {
            let now = std::time::Instant::now();
            times.push((name, now - std::mem::replace(&mut mark, now)));
        };
        let entities = &state.entities;
        let view_entity = view.entity;
        let (time, interval) = (state.clock.time, state.clock.mtime[0] - state.clock.mtime[1]);
        let mut out = Vec::new();
        self.started.retain(|n, _| entities.get(n).is_some_and(|e| e.active));
        // The view entity itself only in third person (`chase`).
        let candidates: Vec<u32> = entities.iter().filter(|(n, e)| (view.chase || **n != view_entity) && drawn(e)).map(|(n, _)| *n).collect();
        // Those the camera may see (`in_sight`): each at the origin of
        // the entity it hangs from, within the largest reach seen of
        // their models (unknown, so seen, until placed once). The others
        // are neither posed nor placed; their frame groups still follow
        // their frames, so an animation shows the right time once seen.
        let mut seen: std::collections::HashSet<u32> = std::collections::HashSet::new();
        for &n in &candidates {
            let mut root = n;
            let mut radius = self.reach(&entities[&n]);
            for _ in 0..RECURSION_LIMIT {
                match entities.get(&root).filter(|e| e.active && e.tag_entity != 0) {
                    Some(e) => {
                        root = e.tag_entity;
                        radius = radius.max(entities.get(&root).map_or(f32::INFINITY, |p| self.reach(p)));
                    }
                    None => break,
                }
            }
            let origin = state.placed(root).map_or_else(|| entities.get(&root).map_or([0.0; 3], |e| e.origin), |(o, _)| o);
            if in_sight(Vec3::from(origin), radius) {
                seen.insert(n);
            } else {
                let e = &entities[&n];
                if let Some(Some(model)) = self.models.get(e.model as usize)
                    && !matches!(model.shape, Shape::Static(_))
                {
                    self.started.entry(n).or_insert(FrameGroups::new(e.frame, time)).see(e.frame, time);
                }
            }
        }
        part("entities: in sight");
        // Pose the skeletal entities seen and the parents they hang from.
        // Their bones alone: the skin follows once placed, for those drawn.
        let mut posing = std::collections::BTreeSet::new();
        for &n in candidates.iter().filter(|n| seen.contains(n)) {
            let mut at = Some(n);
            for _ in 0..RECURSION_LIMIT {
                let Some(k) = at else { break };
                let Some(e) = entities.get(&k).filter(|e| e.active) else { break };
                posing.insert(k);
                at = (e.tag_entity != 0).then_some(e.tag_entity);
            }
        }
        let mut poses: HashMap<u32, Bones> = HashMap::new();
        for k in posing {
            let Some(blend) = self.pose(k, &entities[&k], time, interval) else { continue };
            if let Some(Some(NetModel { shape: Shape::Animated(model), .. })) = self.models.get(entities[&k].model as usize) {
                poses.insert(k, model.blended_bones(&blend));
            }
        }
        part("entities: pose");
        // Where each goes; the first-person weapon (`RENDER_VIEWMODEL`)
        // and your own body (`RENDER_EXTERIORMODEL`), with what hangs
        // from them, are not drawn in the world.
        let mut matrices: HashMap<u32, Affine3A> = HashMap::new();
        let mut numbers = Vec::new();
        for &n in &candidates {
            let Some((m, flags)) = self.world(n, state, view_entity, &poses, RECURSION_LIMIT) else { continue };
            if shown_in_world(flags, view.chase) {
                matrices.insert(n, m);
                numbers.push(n);
            }
        }
        numbers.sort_unstable();
        let (copies, retextures) = self.assign(entities, &numbers, scores);
        part("entities: copies");
        // The moving ones skinned, placed, lit and sent, on every core:
        // each with its frames to blend when it is a model of whole frames.
        let mut moving = Vec::new();
        for (&n, &(index, v, slot)) in numbers.iter().zip(&copies) {
            if slot == usize::MAX || !seen.contains(&n) {
                continue;
            }
            let (e, Some(Some(model))) = (&entities[&n], self.models.get(index)) else { continue };
            let blend = match (&model.shape, poses.get(&n)) {
                (_, Some(_)) => Vec::new(),
                (Shape::Static(_), None) => {
                    let key = StillKey::new(index, matrices[&n], e);
                    if !model.autosprite.contains(&true) && self.still.get(&(model.variants[v].first + slot)).is_some_and(|c| c.key == key) {
                        continue;
                    }
                    Vec::new()
                }
                (Shape::Vertex(_), None) => {
                    let groups = self.started.entry(n).or_insert(FrameGroups::new(e.frame, time));
                    groups.see(e.frame, time);
                    groups.blend(time, interval).to_vec()
                }
                _ => continue,
            };
            moving.push((n, index, model.variants[v].first + slot, blend));
        }
        let models = &self.models;
        let facing = crate::shots::View { right: -view.left, up: view.up };
        let turn = |parts: &mut Vec<Vec<Vertex>>, model: &NetModel| {
            for (part, _) in parts.iter_mut().zip(&model.autosprite).filter(|(_, a)| **a) {
                crate::shots::face_viewer(part, facing);
            }
        };
        let mut ready: HashMap<u32, Ready> = moving
            .into_par_iter()
            .filter_map(|(n, index, copy, blend)| {
                let (e, m) = (&entities[&n], matrices[&n]);
                let model = models.get(index)?.as_ref()?;
                let mut parts = match (&model.shape, poses.get(&n)) {
                    (Shape::Animated(animated), Some(bones)) => {
                        let light = map.bsp.light_at(m.translation.into(), map.grid_size());
                        let shading = Shading::of_entity(e);
                        animated.skinned(bones, |v| place_vertex(&v, m, light.as_ref(), shading))
                    }
                    (Shape::Static(base), _) => place_entity(map, base, e, m),
                    (Shape::Vertex(vertex), _) => place_entity(map, &vertex.blend(&blend), e, m),
                    _ => return None,
                };
                turn(&mut parts, model);
                let ready = Ready::new(parts, Vec3::from(m.translation));
                update(copy, &ready.parts);
                Some((n, ready))
            })
            .collect();
        part("entities: place");
        self.marks.clear();
        self.flags.clear();
        // Glow copies used so far, by model index.
        let mut glows_used: HashMap<usize, usize> = HashMap::new();
        for (n, (index, v, slot)) in numbers.into_iter().zip(copies) {
            if slot == usize::MAX || !seen.contains(&n) {
                continue;
            }
            let e = &entities[&n];
            let Some(Some(model)) = self.models.get(index) else { continue };
            let copy = model.variants[v].first + slot;
            let m = matrices[&n];
            if e.alpha >= 255 {
                self.marks.extend(carried.mark(n, e.tag_entity, m.translation.into()));
                if let (Some(country), Shape::Animated(animated), Some(bones)) = (carried.countries.get(&n), &model.shape, poses.get(&n))
                    && let Some(back) = self.backs.entry(index).or_insert_with(|| Back::find(animated))
                    && let Some(bone) = bones.get(back.bone)
                {
                    let light = map.bsp.light_at(m.translation.into(), map.grid_size());
                    self.flags.push(back.flag(country.clone(), bone_matrix(bone), |v| place_vertex(v, m, light.as_ref(), Shading::of_entity(e))));
                }
            }
            // A still model (an item, a weapon on the floor) already in
            // this copy as it would be placed now: neither placed nor
            // uploaded again. Not for parts turned toward the viewer.
            let still = matches!((&model.shape, poses.get(&n)), (Shape::Static(_), None)) && !model.autosprite.contains(&true);
            let key = StillKey::new(index, m, e);
            if still && let Some(cached) = self.still.get(&copy).filter(|c| c.key == key) {
                let (origin, lo, hi) = (Vec3::from(m.translation), cached.lo, cached.hi);
                out.push((copy, Some((origin, lo, hi))));
                if e.alpha >= 255 {
                    for (ring, look) in carried.auras(n, e.effects).into_iter().enumerate() {
                        let used = glows_used.entry(index).or_default();
                        let Some(glow) = model.glow_copy(*used) else { break };
                        *used += 1;
                        let inflate = GLOW_INFLATE * (ring + 1) as f32;
                        update(glow, &armor_glow(&cached.placed, look, (lo + hi) / 2.0, inflate));
                        out.push((glow, Some((origin, lo - Vec3::splat(inflate), hi + Vec3::splat(inflate)))));
                    }
                }
                continue;
            }
            let origin = Vec3::from(m.translation);
            let Ready { parts: placed, lo, hi } = match (&model.shape, ready.remove(&n)) {
                (_, Some(ready)) => ready,
                (Shape::Sprite(sprite), None) => {
                    let groups = self.started.entry(n).or_insert(FrameGroups::new(e.frame, time));
                    groups.see(e.frame, time);
                    // `r_lerpsprites 0`: the current frame alone.
                    let (scene, seconds, _) = groups.blend(time, interval)[0];
                    let mut parts = sprite.place(m, e.scale as f32 / 16.0, view, scene, seconds, e.alpha.clamp(0, 255) as u8);
                    turn(&mut parts, model);
                    let ready = Ready::new(parts, origin);
                    update(copy, &ready.parts);
                    ready
                }
                _ => continue,
            };
            let reach = (lo - origin).abs().max((hi - origin).abs()).max_element() / scale_of(e);
            let known = self.reaches.entry(index).or_insert(0.0);
            *known = known.max(reach);
            out.push((copy, Some((origin, lo, hi))));
            if e.alpha >= 255 {
                // The rings, the most important one closest to the body.
                for (ring, look) in carried.auras(n, e.effects).into_iter().enumerate() {
                    let used = glows_used.entry(index).or_default();
                    let Some(glow) = model.glow_copy(*used) else { break };
                    *used += 1;
                    let inflate = GLOW_INFLATE * (ring + 1) as f32;
                    update(glow, &armor_glow(&placed, look, (lo + hi) / 2.0, inflate));
                    out.push((glow, Some((origin, lo - Vec3::splat(inflate), hi + Vec3::splat(inflate)))));
                }
            }
            if still {
                self.still.insert(copy, StillPlaced { key, placed, lo, hi });
            } else {
                self.still.remove(&copy);
            }
        }
        part("entities: send");
        let shown: std::collections::HashSet<usize> = out.iter().map(|(c, _)| *c).collect();
        for model in self.models.iter().flatten() {
            let glow = model.glow.iter().map(|&(_, first, count)| first..first + count);
            for copies in model.variants.iter().map(|v| v.first..v.first + v.pool).chain(glow) {
                for copy in copies {
                    if !shown.contains(&copy) {
                        out.push((copy, None));
                    }
                }
            }
        }
        part("entities: hide");
        self.times = times;
        (out, retextures)
    }

    /// A skeletal entity's pose at `time`: its frame groups blended,
    /// played from when that frame began.
    /// That is its frames to blend ([`AnimatedModel::blend_with_bones`]),
    /// `None` for a model without bones.
    fn pose(&mut self, n: u32, e: &NetEntity, time: f64, interval: f64) -> Option<Vec<(usize, f32, f32)>> {
        let Some(Some(model)) = self.models.get(e.model as usize) else { return None };
        let Shape::Animated(_) = &model.shape else { return None };
        let groups = self.started.entry(n).or_insert(FrameGroups::new(e.frame, time));
        groups.see(e.frame, time);
        Some(groups.blend(time, interval).to_vec())
    }

    /// `CL_UpdateNetworkEntity`'s matrix of entity `n` and its render
    /// flags: its own origin, angles (an alias model's pitch reversed)
    /// and scale, after its parent's matrix and the parent's bone
    /// `tagindex - 1` when attached (`tagentity`), the parent's
    /// `RENDER_VIEWMODEL` and `RENDER_EXTERIORMODEL` carrying over. The
    /// view entity is `RENDER_EXTERIORMODEL` (your own model, and what
    /// hangs from it, shows only in chase view).
    /// `None` when it or a parent is inactive, or the chain is deeper
    /// than `depth`. A parent without a skeletal pose hangs it from its
    /// MD3 tag in its current frame (`Mod_Alias_GetTagMatrix`), not
    /// blended with the previous frame.
    fn world(&self, n: u32, state: &crate::client::ParseState, view_entity: u32, poses: &HashMap<u32, Bones>, depth: usize) -> Option<(Affine3A, i32)> {
        if depth == 0 {
            return None;
        }
        let e = state.entities.get(&n).filter(|e| e.active)?;
        let (origin, angles) = state.placed(n).unwrap_or((e.origin, e.angles));
        // Every model loaded is an alias model but sprites.
        let alias = matches!(self.models.get(e.model as usize), Some(Some(m)) if !matches!(m.shape, Shape::Sprite(_)));
        let local = local_matrix(origin, angles, e.scale, alias);
        let own = if n == view_entity { e.flags | RENDER_EXTERIORMODEL } else { e.flags };
        if e.tag_entity == 0 {
            return Some((local, own));
        }
        let (parent, parent_flags) = self.world(e.tag_entity, state, view_entity, poses, depth - 1)?;
        let tag = (e.tag_index >= 1)
            .then(|| match poses.get(&e.tag_entity) {
                Some(bones) => bones.get(e.tag_index as usize - 1).map(bone_matrix),
                None => {
                    let p = state.entities.get(&e.tag_entity)?;
                    let tags = self.models.get(p.model as usize)?.as_ref()?.md3_tags.as_ref()?;
                    tags.matrix(e.tag_index as usize - 1, &[(p.frame.max(0) as usize, 1.0)]).as_ref().map(bone_matrix)
                }
            })
            .flatten()
            .unwrap_or(Affine3A::IDENTITY);
        Some((parent * tag * local, own | (parent_flags & (RENDER_VIEWMODEL | RENDER_EXTERIORMODEL))))
    }

    /// Which copy each entity of `numbers` takes: its model index, set and
    /// place in the set (`usize::MAX`: none). Entities first take sets
    /// already in their look; the rest take a set another put in their
    /// look this frame, else a set nobody uses this frame, which changes
    /// looks, else any set with room.
    fn assign(&mut self, entities: &Entities, numbers: &[u32], scores: &[Score]) -> (Vec<(usize, usize, usize)>, Vec<Retexture>) {
        let mut used: Vec<Vec<usize>> = self.models.iter().map(|m| m.as_ref().map_or(Vec::new(), |m| vec![0; m.variants.len()])).collect();
        let mut out = vec![(0, 0, usize::MAX); numbers.len()];
        let mut retextures = Vec::new();
        let looks: Vec<Option<(usize, Look)>> = numbers
            .iter()
            .map(|n| {
                let e = &entities[n];
                let index = e.model as usize;
                let model = self.models.get(index)?.as_ref()?;
                Some((index, model.look(e, scores)))
            })
            .collect();
        let take = |used: &mut Vec<Vec<usize>>, index: usize, v: usize, pool: usize| {
            let slot = used[index][v];
            (slot < pool).then(|| {
                used[index][v] += 1;
                slot
            })
        };
        // Translucent entities in the ghost set, when it has room.
        for (i, look) in looks.iter().enumerate() {
            let Some((index, _)) = *look else { continue };
            if entities[&numbers[i]].alpha >= 255 {
                continue;
            }
            let model = self.models[index].as_ref().unwrap();
            if let Some(v) = model.variants.iter().position(|v| v.ghost)
                && let Some(slot) = take(&mut used, index, v, model.variants[v].pool)
            {
                out[i] = (index, v, slot);
            }
        }
        // Sets already in the look.
        for (i, look) in looks.iter().enumerate() {
            let Some((index, look)) = *look else { continue };
            if out[i].2 != usize::MAX {
                continue;
            }
            let model = self.models[index].as_ref().unwrap();
            for (v, variant) in model.variants.iter().enumerate() {
                if !variant.ghost
                    && variant.look == look
                    && let Some(slot) = take(&mut used, index, v, variant.pool)
                {
                    out[i] = (index, v, slot);
                    break;
                }
            }
        }
        // A free set changes looks; else any room.
        for (i, look) in looks.iter().enumerate() {
            let Some((index, look)) = *look else { continue };
            if out[i].2 != usize::MAX {
                continue;
            }
            let palette = self.palette.as_ref();
            let model = self.models[index].as_mut().unwrap();
            // A set an entity before put in this look.
            if let Some((v, slot)) = (0..model.variants.len())
                .filter(|&v| !model.variants[v].ghost && model.variants[v].look == look)
                .find_map(|v| take(&mut used, index, v, model.variants[v].pool).map(|slot| (v, slot)))
            {
                out[i] = (index, v, slot);
                continue;
            }
            if let Some(v) = (0..model.variants.len()).find(|&v| !model.variants[v].ghost && used[index][v] == 0) {
                model.variants[v].look = look;
                let target = model.variants[v].model;
                let images = model.images(look, palette);
                for (part, image) in images.into_iter().enumerate() {
                    if let Some(image) = image {
                        retextures.push((target, part, image));
                    }
                }
                if let Some(slot) = take(&mut used, index, v, model.variants[v].pool) {
                    out[i] = (index, v, slot);
                }
                continue;
            }
            // Short of sets in this look: grow the model.
            self.short.insert(index);
            if let Some((v, slot)) =
                model.variants.iter().enumerate().filter(|(_, variant)| !variant.ghost).find_map(|(v, variant)| take(&mut used, index, v, variant.pool).map(|slot| (v, slot)))
            {
                out[i] = (index, v, slot);
            }
        }
        (out, retextures)
    }
}

/// `part` alpha blended, two-sided as the game's translucent models.
fn blended_part(mut part: ModelPart) -> ModelPart {
    let name = part.material.name.clone();
    let info = part.material.info.get_or_insert_with(|| ShaderInfo { name, ..Default::default() });
    info.blend = Blend::Alpha;
    info.alpha_test = false;
    part
}

/// How far the first aura stands out of the model, in units; the second
/// ring stands twice as far.
const GLOW_INFLATE: f32 = 2.5;

/// The most auras drawn around one player ([`auras`]): two rings keep
/// it readable.
pub const AURA_RINGS: usize = 2;

/// A part of the armour glow: the model's triangles in the aura's
/// material ([`crate::render::AURA_MATERIAL`]), coloured per vertex by
/// [`armor_glow`].
pub fn glow_part(mut part: ModelPart) -> ModelPart {
    let white = Image { width: 1, height: 1, rgba: std::sync::Arc::new(vec![255; 4]), compressed: None };
    part.material = Material {
        name: crate::render::AURA_MATERIAL.into(),
        info: Some(ShaderInfo { name: crate::render::AURA_MATERIAL.into(), blend: Blend::Additive, ..Default::default() }),
        image: Some(white),
        frames: Vec::new(),
        detail: Default::default(),
    };
    part
}

/// The armour glow's colour for `armor` points: green when low, yellow
/// at 100, orange at 200 (the most Rexuiz gives) and over, red being
/// megahealth's; and its strength, from a faint 0.35 to 1 at 100 points.
pub fn armor_color(armor: f32) -> (Vec3, f32) {
    let (green, yellow, orange) = (Vec3::new(0.2, 1.0, 0.2), Vec3::new(1.0, 0.9, 0.15), Vec3::new(1.0, 0.45, 0.05));
    let t = (armor / 100.0).clamp(0.0, 2.0);
    let color = if t <= 1.0 { green.lerp(yellow, t) } else { yellow.lerp(orange, t - 1.0) };
    (color, 0.35 + 0.65 * t.min(1.0))
}

/// An aura's look: colour (0 to 1 per channel, strength included) and
/// whether it pulses fast (a powerup) rather than breathing (armour).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct AuraLook {
    pub color: Vec3,
    pub fast: bool,
}

/// What the server tells of its players ([`crate::client::Session`]'s
/// `armor_glow` and `mega`, by entity), and how to show it.
pub struct Carried<'a> {
    pub style: Style,
    pub armor: &'a HashMap<u32, f32>,
    pub mega: &'a std::collections::HashSet<u32>,
    /// The flag to draw on the back of each entity ([`crate::flags`]).
    pub countries: &'a HashMap<u32, String>,
}

impl Carried<'_> {
    /// The auras of entity `n`.
    fn auras(&self, n: u32, effects: u32) -> Vec<AuraLook> {
        auras(self.style, effects, self.mega.contains(&n), self.armor.get(&n).copied())
    }

    /// The icons of entity `n`, at `origin`, attached to `parent` (0 for
    /// none), if it has any. A split model's torso hangs from the body, a
    /// player told too: one of them is marked. The body itself hangs from
    /// the player's own entity, which is never told.
    fn mark(&self, n: u32, parent: u32, origin: Vec3) -> Option<Mark> {
        if self.armor.contains_key(&parent) || self.mega.contains(&parent) {
            return None;
        }
        let mark = Mark { origin, armor: self.armor.get(&n).copied().unwrap_or(0.0), mega: self.mega.contains(&n) };
        (self.style == Style::Icons && (mark.mega || mark.armor > 0.0)).then_some(mark)
    }
}

/// The auras of a player drawn with `effects`, `mega` (a Rust server's
/// `rs_mega`) and `armor` points (`rs_armor`): at most [`AURA_RINGS`],
/// the most important first (closest to the body). Order: powerups, as
/// they matter most in a fight, the shield (`EF_RED`) purple and strength
/// (`EF_BLUE`) blue, pulsing fast; then megahealth red; then the armour
/// ([`armor_color`]). With [`Style::Icons`] the last two are icons
/// ([`crate::marks`]) instead; with [`Style::Off`] there are none.
pub fn auras(style: Style, effects: u32, mega: bool, armor: Option<f32>) -> Vec<AuraLook> {
    if style == Style::Off {
        return Vec::new();
    }
    let (mega, armor) = if style == Style::Glow { (mega, armor) } else { (false, None) };
    let mut out = Vec::new();
    if effects & EF_RED != 0 {
        out.push(AuraLook { color: Vec3::new(0.65, 0.1, 1.0), fast: true });
    }
    if effects & EF_BLUE != 0 {
        out.push(AuraLook { color: Vec3::new(0.2, 0.4, 1.0), fast: true });
    }
    if mega {
        out.push(AuraLook { color: Vec3::new(1.0, 0.1, 0.1), fast: false });
    }
    if let Some(a) = armor.filter(|a| *a > 0.0) {
        let (color, strength) = armor_color(a);
        out.push(AuraLook { color: color * strength, fast: false });
    }
    out.truncate(AURA_RINGS);
    out
}

/// The aura over a model placed as `placed`, in `look`: each vertex
/// pushed `inflate` units out from `center` (the model's middle;
/// its normals do not all point outward), in the look's colour, with
/// alpha 0 for a fast pulse and 255 for a slow one. The aura's shader
/// (`fs_aura`) lights it by its outline, per pixel, and makes it pulse.
pub fn armor_glow(placed: &[Vec<Vertex>], look: AuraLook, center: Vec3, inflate: f32) -> Vec<Vec<Vertex>> {
    let c = look.color * 255.0;
    let color = [c.x.clamp(0.0, 255.0) as u8, c.y.clamp(0.0, 255.0) as u8, c.z.clamp(0.0, 255.0) as u8, if look.fast { 0 } else { 255 }];
    placed
        .iter()
        .map(|p| {
            p.iter()
                .map(|v| {
                    let at = Vec3::from(v.position);
                    let out = (at - center).normalize_or_zero();
                    Vertex { position: (at + out * inflate).into(), color, ..*v }
                })
                .collect()
        })
        .collect()
}

/// Whether an entity is drawn at all: active, with a model, not
/// `EF_NODRAW`, not fully transparent.
fn drawn(e: &NetEntity) -> bool {
    e.active && e.model != 0 && e.effects & EF_NODRAW == 0 && e.alpha > 0
}

/// An entity's model vertices in the world: through its matrix (see
/// [`NetModels::world`]), lit where it stands, with its alpha.
fn place_entity(map: &Map, parts: &[Vec<Vertex>], e: &NetEntity, m: Affine3A) -> Vec<Vec<Vertex>> {
    let light = map.bsp.light_at(m.translation.into(), map.grid_size());
    let shading = Shading::of_entity(e);
    parts.iter().map(|p| p.iter().map(|v| place_vertex(v, m, light.as_ref(), shading)).collect()).collect()
}

/// How an entity's vertices are shaded: `EF_FULLBRIGHT` and its alpha
/// (0..=255).
#[derive(Clone, Copy)]
struct Shading {
    fullbright: bool,
    alpha: u8,
}

impl Shading {
    fn of_entity(e: &NetEntity) -> Self {
        Self { fullbright: e.effects & EF_FULLBRIGHT != 0, alpha: e.alpha.clamp(0, 255) as u8 }
    }
}

/// One vertex of a model in the world, in one pass (it was two, each
/// with its own copy): turned and moved by `m`, lit as
/// `Map::place_vertices_axes` lights (the light grid's sample at the
/// origin, its direction against the turned normal; half grey without
/// a grid), then made full bright for `EF_FULLBRIGHT` and given the
/// entity's alpha.
fn place_vertex(v: &Vertex, m: Affine3A, light: Option<&rexuiz_assets::bsp::GridLight>, shading: Shading) -> Vertex {
    let normal = (Mat3::from(m.matrix3) * Vec3::from(v.normal)).normalize_or_zero();
    let color = if shading.fullbright {
        [FULLBRIGHT_COLOR, FULLBRIGHT_COLOR, FULLBRIGHT_COLOR, shading.alpha]
    } else {
        let lit: [f32; 3] = match light {
            Some(l) => {
                let d = normal.dot(Vec3::from(l.direction)).max(0.0);
                std::array::from_fn(|k| l.ambient[k] + l.directed[k] * d)
            }
            None => [0.5; 3],
        };
        let channel = |c: f32| (c.clamp(0.0, 1.0) * 255.0) as u8;
        [channel(lit[0]), channel(lit[1]), channel(lit[2]), shading.alpha]
    };
    let lightmap_coord = light.filter(|_| !shading.fullbright).map_or([0.0; 2], |l| rexuiz_assets::map::light_coord(l.direction));
    Vertex { position: m.transform_point3(Vec3::from(v.position)).into(), normal: normal.into(), color, lightmap_coord, ..*v }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_armour_glow_goes_green_to_orange_and_lights_the_rim() {
        let (low, faint) = armor_color(10.0);
        let (mid, _) = armor_color(100.0);
        let (full, strong) = armor_color(200.0);
        assert!(low.y > low.x && mid.x > 0.9 && mid.y > 0.8 && full.x > full.y && full.y > 0.3);
        assert!(faint < strong && strong == 1.0 && armor_color(500.0) == armor_color(200.0));
        // Every vertex takes the armour's colour and stands out from the
        // middle (the shader lights the outline).
        let v = |position: [f32; 3]| Vertex { position, texcoord: [0.0; 2], lightmap_coord: [0.0; 2], normal: [0.0, 0.0, -1.0], color: [0; 4] };
        let look = auras(Style::Glow, 0, false, Some(200.0))[0];
        let glow = armor_glow(&[vec![v([10.0, 0.0, 0.0]), v([0.0, -4.0, 0.0])]], look, Vec3::ZERO, GLOW_INFLATE);
        let (a, b) = (glow[0][0], glow[0][1]);
        assert_eq!((a.position, b.position), ([10.0 + GLOW_INFLATE, 0.0, 0.0], [0.0, -4.0 - GLOW_INFLATE, 0.0]));
        assert!(a.color == b.color && a.color[0] > 200 && a.color[1] < 150 && a.color[3] == 255, "{a:?}");
    }

    #[test]
    fn a_split_model_is_marked_once() {
        let (armor, mega) = (HashMap::from([(55, 50.0), (56, 50.0)]), std::collections::HashSet::from([55, 56]));
        let mut carried = Carried { style: Style::Icons, armor: &armor, mega: &mega, countries: &HashMap::new() };
        // The body, attached to player 3; its torso; someone else.
        assert_eq!(carried.mark(55, 3, Vec3::X), Some(Mark { origin: Vec3::X, armor: 50.0, mega: true }));
        assert_eq!((carried.mark(56, 55, Vec3::X), carried.mark(9, 0, Vec3::X)), (None, None));
        carried.style = Style::Glow;
        assert_eq!(carried.mark(55, 3, Vec3::X), None);
    }

    #[test]
    fn powerups_outshine_megahealth_which_outshines_armour() {
        let purple = |l: &AuraLook| l.fast && l.color.x > 0.5 && l.color.z > 0.9;
        let blue = |l: &AuraLook| l.fast && l.color.z > 0.9 && l.color.x < 0.3;
        let red = |l: &AuraLook| !l.fast && l.color.x > 0.9 && l.color.y.max(l.color.z) < 0.2;
        let armour = |l: &AuraLook| !l.fast && l.color.y > l.color.x;
        // Two rings at most, the most important inside.
        let all = auras(Style::Glow, EF_RED | EF_BLUE, true, Some(50.0));
        assert!(all.len() == 2 && purple(&all[0]) && blue(&all[1]));
        let a = auras(Style::Glow, EF_BLUE, true, Some(50.0));
        assert!(blue(&a[0]) && red(&a[1]));
        let a = auras(Style::Glow, 0, true, Some(50.0));
        assert!(red(&a[0]) && armour(&a[1]));
        let a = auras(Style::Glow, EF_RED, false, Some(50.0));
        assert!(purple(&a[0]) && armour(&a[1]));
        // As icons, only the powerups glow; off, nothing does.
        let a = auras(Style::Icons, EF_RED, true, Some(50.0));
        assert!(a.len() == 1 && purple(&a[0]));
        assert!(auras(Style::Off, EF_RED | EF_BLUE, true, Some(50.0)).is_empty());
        assert!(auras(Style::Glow, 0, false, None).is_empty() && auras(Style::Glow, 0, false, Some(0.0)).is_empty());
        // Their glow's alpha tells the shader the pace.
        let v = Vertex { position: [1.0, 0.0, 0.0], texcoord: [0.0; 2], lightmap_coord: [0.0; 2], normal: [1.0, 0.0, 0.0], color: [0; 4] };
        assert_eq!(armor_glow(&[vec![v]], auras(Style::Glow, EF_RED, false, None)[0], Vec3::ZERO, GLOW_INFLATE)[0][0].color[3], 0);
    }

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

    fn image(v: u8) -> Image {
        Image { width: 1, height: 1, rgba: std::sync::Arc::new(vec![v, v, v, 255]), compressed: None }
    }

    /// A model of one part, with a shirt mask when `colored`, and `skins`
    /// skins, in [`VARIANTS`] sets.
    fn model(colored: bool, skins: usize) -> NetModel {
        let part = |n: usize| SkinPart { image: Some(image(n as u8 * 10)), shirt: colored.then(|| image(255)), pants: None };
        NetModel {
            shape: Shape::Static(vec![Vec::new()]),
            variants: (0..VARIANTS)
                .map(|v| Variant { model: 100 + v, first: v * VARIANT_POOL, pool: VARIANT_POOL, look: Look::default(), ghost: false })
                .chain(std::iter::once(Variant { model: 200, first: 1000, pool: 1, look: Look::default(), ghost: true }))
                .collect(),
            skins: (0..skins).map(|n| vec![part(n)]).collect(),
            colored,
            glow: Vec::new(),
            md3_tags: None,
            autosprite: Vec::new(),
        }
    }

    #[test]
    fn looks_follow_the_skin_the_slot_and_the_colormap() {
        let scores = vec![Score { colors: 0x4c, ..Score::default() }, Score { colors: 0x1d, ..Score::default() }];
        let player = NetEntity { active: true, model: 1, colormap: 2, skin: 1, ..NetEntity::default() };
        let m = model(true, 2);
        assert_eq!(m.look(&player, &scores), Look { skin: 1, colors: Some(0x1d) });
        // The colours themselves; a skin past the last; no slot.
        assert_eq!(m.look(&NetEntity { flags: RENDER_COLORMAPPED, colormap: 0x5e, skin: 7, ..player.clone() }, &scores), Look { skin: 0, colors: Some(0x5e) });
        assert_eq!(m.look(&NetEntity { colormap: 0, ..player.clone() }, &scores), Look { skin: 1, colors: None });
        assert_eq!(m.look(&NetEntity { colormap: 9, ..player.clone() }, &scores), Look { skin: 1, colors: None });
        // Without masks, no colours.
        assert_eq!(model(false, 2).look(&player, &scores).colors, None);
        // Colours add to the masked texels only; none leaves the image.
        let palette = Colormap { shirt: [[255, 0, 0]; 16], pants: [[0, 0, 255]; 16] };
        let colored = m.images(Look { skin: 1, colors: Some(0) }, Some(&palette));
        assert_eq!(colored[0].as_ref().unwrap().image().rgba[..3], [255, 10, 10]);
        assert_eq!(m.images(Look { skin: 1, colors: None }, Some(&palette))[0].as_ref().unwrap().image().rgba[..3], [10, 10, 10]);
    }

    #[test]
    fn sets_change_looks_only_when_a_new_look_comes() {
        let mut models = NetModels { models: vec![None, Some(model(true, 1))], names: Vec::new(), palette: None, started: HashMap::new(), short: Default::default(), still: HashMap::new(), reaches: HashMap::new(), times: Vec::new(), marks: Vec::new(), flags: Vec::new(), backs: HashMap::new() };
        let scores = vec![Score { colors: 0x11, ..Score::default() }, Score { colors: 0x22, ..Score::default() }];
        let entity = |slot: i32| NetEntity { active: true, model: 1, colormap: slot, ..NetEntity::default() };
        let entities: Entities = [(3, entity(1)), (4, entity(2)), (5, entity(1))].into_iter().collect();
        let (copies, retextures) = models.assign(&entities, &[3, 4, 5], &scores);
        // Two looks: two sets retextured; the third entity joins the first.
        assert_eq!(copies, [(1, 0, 0), (1, 1, 0), (1, 0, 1)]);
        assert_eq!(retextures.iter().map(|r| (r.0, r.1)).collect::<Vec<_>>(), [(100, 0), (101, 0)]);
        // The next frame keeps them, in any order.
        let (copies, retextures) = models.assign(&entities, &[5, 4, 3], &scores);
        assert_eq!((copies, retextures.len()), (vec![(1, 0, 0), (1, 1, 0), (1, 0, 1)], 0));
        // A new renderer (graphics applied) starts in the default look:
        // the same sets are given their looks again.
        models.renderer_rebuilt();
        let (copies, retextures) = models.assign(&entities, &[3, 4, 5], &scores);
        assert_eq!(copies, [(1, 0, 0), (1, 1, 0), (1, 0, 1)]);
        assert_eq!(retextures.iter().map(|r| (r.0, r.1)).collect::<Vec<_>>(), [(100, 0), (101, 0)]);
        // Past every set, an entity takes any room left.
        let many: Entities = (0..VARIANTS as u32 + 1).map(|n| (n + 10, NetEntity { flags: RENDER_COLORMAPPED, colormap: n as i32, ..entity(0) })).collect();
        let numbers: Vec<u32> = (10..VARIANTS as u32 + 11).collect();
        let (copies, _) = models.assign(&many, &numbers, &scores);
        assert_eq!(copies[VARIANTS], (1, 0, 1));
        assert_eq!(VARIANT_POOL, 2);
        // A ghost item (alpha 33) takes the blended set; a second one,
        // past its room, an opaque copy.
        let ghosts: Entities = [(3, NetEntity { alpha: 33, ..entity(1) }), (4, NetEntity { alpha: 33, ..entity(1) })].into_iter().collect();
        let (copies, _) = models.assign(&ghosts, &[3, 4], &scores);
        assert_eq!(copies[0], (1, VARIANTS, 0));
        assert_ne!(copies[1].1, VARIANTS);
    }

    #[test]
    fn models_short_of_copies_grow_new_sets() {
        // The renderer's models: one per set, two copies each, the ghost
        // set last, numbered as the test model numbers them.
        let mut m = model(true, 1);
        let mut placed = Vec::new();
        for (k, v) in m.variants.iter_mut().enumerate() {
            v.model = k;
            v.first = placed.iter().map(|p: &crate::render::PlacedModel| p.instances.len()).sum();
            let instances = (0..v.pool).map(|_| crate::render::Instance { origin: [0.0; 3], spins: false, parts: vec![Vec::new()] }).collect();
            placed.push(crate::render::PlacedModel { parts: vec![test_part()], instances });
        }
        let mut models = NetModels { models: vec![None, Some(m)], names: Vec::new(), palette: None, started: HashMap::new(), short: Default::default(), still: HashMap::new(), reaches: HashMap::new(), times: Vec::new(), marks: Vec::new(), flags: Vec::new(), backs: HashMap::new() };
        let scores = vec![Score::default()];
        // One look more than there are sets: one entity in another's look.
        let many: Entities = (0..=VARIANTS as u32).map(|n| (n + 10, NetEntity { active: true, model: 1, flags: RENDER_COLORMAPPED, colormap: n as i32, ..NetEntity::default() })).collect();
        let numbers: Vec<u32> = (10..=VARIANTS as u32 + 10).collect();
        models.assign(&many, &numbers, &scores);
        assert!(models.short_of_copies());
        let copies_before: usize = placed.iter().map(|p| p.instances.len()).sum();
        assert_eq!(models.grow(&mut placed, &mut Vec::new()), GROWN_SETS * VARIANT_POOL);
        assert!(!models.short_of_copies());
        // The new sets come after every copy there was.
        let grown = models.models[1].as_ref().unwrap();
        assert_eq!(grown.variants.len(), VARIANTS + 1 + GROWN_SETS);
        assert_eq!(grown.variants[VARIANTS + 1].first, copies_before);
        // Each entity now has a set in its own look.
        let (copies, _) = models.assign(&many, &numbers, &scores);
        let sets: std::collections::HashSet<usize> = copies.iter().map(|c| c.1).collect();
        assert_eq!(sets.len(), VARIANTS + 1);
        assert!(!models.short_of_copies());
        // Up to the limit, no further.
        for _ in 0..20 {
            models.short.insert(1);
            models.grow(&mut placed, &mut Vec::new());
        }
        assert_eq!(models.models[1].as_ref().unwrap().opaque_copies(), MAX_POOL);
    }

    fn test_part() -> ModelPart {
        ModelPart {
            material: Material { name: "test".into(), info: None, image: None, frames: Vec::new(), detail: Default::default() },
            vertices: Vec::new(),
            indices: Vec::new(),
        }
    }

    #[test]
    fn attached_entities_follow_their_parent_and_its_bones() {
        let models = NetModels { models: vec![None], names: Vec::new(), palette: None, started: HashMap::new(), short: Default::default(), still: HashMap::new(), reaches: HashMap::new(), times: Vec::new(), marks: Vec::new(), flags: Vec::new(), backs: HashMap::new() };
        let mut state = crate::client::ParseState::default();
        let at = |origin: [f32; 3], yaw: f32| NetEntity { active: true, origin, angles: [0.0, yaw, 0.0], ..NetEntity::default() };
        // A parent turned 90 degrees; a child 10 units ahead of it.
        state.entities.insert(1, at([100.0, 0.0, 0.0], 90.0));
        state.entities.insert(2, NetEntity { tag_entity: 1, ..at([10.0, 0.0, 0.0], 0.0) });
        // A grandchild on the child's bone 1 (tag 2), which is 5 up.
        state.entities.insert(3, NetEntity { tag_entity: 2, tag_index: 2, ..at([0.0; 3], 0.0) });
        let bone = [1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 5.0];
        let mut poses = HashMap::new();
        poses.insert(2, vec![[0.0; 12], bone]);
        let (m, _) = models.world(2, &state, 0, &poses, RECURSION_LIMIT).unwrap();
        assert!((Vec3::from(m.translation) - Vec3::new(100.0, 10.0, 0.0)).length() < 1e-4, "{m:?}");
        let (m, _) = models.world(3, &state, 0, &poses, RECURSION_LIMIT).unwrap();
        assert!((Vec3::from(m.translation) - Vec3::new(100.0, 10.0, 5.0)).length() < 1e-4, "{m:?}");
        // A bone past the last: the parent's own place.
        state.entities.get_mut(&3).unwrap().tag_index = 9;
        let (m, _) = models.world(3, &state, 0, &poses, RECURSION_LIMIT).unwrap();
        assert!((Vec3::from(m.translation) - Vec3::new(100.0, 10.0, 0.0)).length() < 1e-4);
        // The view model's flag carries over; an inactive parent hides.
        state.entities.get_mut(&1).unwrap().flags = RENDER_VIEWMODEL;
        assert_eq!(models.world(3, &state, 0, &poses, RECURSION_LIMIT).unwrap().1 & RENDER_VIEWMODEL, RENDER_VIEWMODEL);
        state.entities.get_mut(&1).unwrap().active = false;
        assert!(models.world(3, &state, 0, &poses, RECURSION_LIMIT).is_none());
        // What hangs from the view entity is your own: hidden.
        state.entities.get_mut(&1).unwrap().active = true;
        state.entities.get_mut(&1).unwrap().flags = 0;
        assert_eq!(models.world(3, &state, 1, &poses, RECURSION_LIMIT).unwrap().1, RENDER_EXTERIORMODEL);
        assert_eq!(models.world(3, &state, 0, &poses, RECURSION_LIMIT).unwrap().1, 0);
        // A loop ends at the recursion limit.
        state.entities.insert(4, NetEntity { tag_entity: 5, ..at([0.0; 3], 0.0) });
        state.entities.insert(5, NetEntity { tag_entity: 4, ..at([0.0; 3], 0.0) });
        assert!(models.world(4, &state, 0, &poses, RECURSION_LIMIT).is_none());
    }

    #[test]
    fn what_hangs_from_an_md3_tag_follows_it() {
        // A car (model 1) turned 90 degrees, whose tag 2 in frame 0 is
        // 68 ahead, 42 left and 24 up, turned over; a wheel on that tag.
        let turned_over = [-1.0, 0.0, 0.0, 68.0, 0.0, 1.0, 0.0, 42.0, 0.0, 0.0, -1.0, 24.0];
        let tags = rexuiz_assets::tags::TagModel::Md3 { names: vec!["wheel_f_r".into(), "wheel_f_l".into()], frames: vec![vec![rexuiz_assets::tags::IDENTITY, turned_over]] };
        let car = NetModel { md3_tags: Some(tags), ..model(false, 1) };
        let models = NetModels { models: vec![None, Some(car)], names: Vec::new(), palette: None, started: HashMap::new(), short: Default::default(), still: HashMap::new(), reaches: HashMap::new(), times: Vec::new(), marks: Vec::new(), flags: Vec::new(), backs: HashMap::new() };
        let mut state = crate::client::ParseState::default();
        state.entities.insert(1, NetEntity { active: true, model: 1, origin: [100.0, 0.0, 0.0], angles: [0.0, 90.0, 0.0], ..NetEntity::default() });
        state.entities.insert(2, NetEntity { active: true, tag_entity: 1, tag_index: 2, ..NetEntity::default() });
        let (m, _) = models.world(2, &state, 0, &HashMap::new(), RECURSION_LIMIT).unwrap();
        // Ahead is +y once turned, left is -x.
        assert!((Vec3::from(m.translation) - Vec3::new(100.0 - 42.0, 68.0, 24.0)).length() < 1e-3, "{m:?}");
        assert!((Vec3::from(m.matrix3.z_axis) - Vec3::NEG_Z).length() < 1e-4, "turned over: {m:?}");
        // A tag past the last: the car's own place.
        state.entities.get_mut(&2).unwrap().tag_index = 3;
        let (m, _) = models.world(2, &state, 0, &HashMap::new(), RECURSION_LIMIT).unwrap();
        assert!((Vec3::from(m.translation) - Vec3::new(100.0, 0.0, 0.0)).length() < 1e-4);
    }

    #[test]
    fn a_model_reaches_unknown_until_placed_then_by_scale() {
        let mut models = NetModels::none();
        let e = NetEntity { model: 3, scale: 16, ..NetEntity::default() };
        assert!(models.reach(&e).is_infinite());
        models.reaches.insert(3, 40.0);
        assert_eq!(models.reach(&e), 40.0 * REACH_MARGIN + REACH_SLACK);
        // Twice as big, twice as far.
        assert_eq!(models.reach(&NetEntity { scale: 32, ..e }), 80.0 * REACH_MARGIN + REACH_SLACK);
    }

    #[test]
    fn full_bright_entities_are_not_lit() {
        let v = Vertex { position: [1.0, 0.0, 0.0], texcoord: [0.0; 2], lightmap_coord: [0.0; 2], normal: [0.0, 0.0, 1.0], color: [3, 4, 5, 255] };
        let light = rexuiz_assets::bsp::GridLight { ambient: [0.25; 3], directed: [0.5; 3], direction: [0.0, 0.0, 1.0] };
        let m = Affine3A::from_translation(Vec3::new(10.0, 0.0, 0.0));
        // Lit: ambient plus the directed light facing the normal.
        let lit = place_vertex(&v, m, Some(&light), Shading::of_entity(&NetEntity { alpha: 255, ..NetEntity::default() }));
        assert_eq!(lit.color, [191, 191, 191, 255]);
        assert_eq!(lit.position, [11.0, 0.0, 0.0]);
        // Without a light grid, half grey.
        assert_eq!(place_vertex(&v, m, None, Shading { fullbright: false, alpha: 255 }).color, [127, 127, 127, 255]);
        // An item (`EF_FULLBRIGHT` with `EF_LOWPRECISION`), half seen.
        let item = place_vertex(&v, m, Some(&light), Shading::of_entity(&NetEntity { effects: 0x400200, alpha: 128, ..NetEntity::default() }));
        assert_eq!(item.color, [FULLBRIGHT_COLOR, FULLBRIGHT_COLOR, FULLBRIGHT_COLOR, 128]);
    }

    #[test]
    fn sprites_face_the_view_and_play_their_scenes() {
        // A 16 by 16 frame centred left-right, its top 8 up; then a scene
        // of two frames, 0.5 s each.
        let sprite = SpriteShape {
            orientation: rexuiz_assets::sprite::VP_PARALLEL,
            frames: vec![[-8.0, 8.0, -8.0, 8.0], [0.0, 1.0, 0.0, 1.0], [0.0, 2.0, 0.0, 2.0]],
            scenes: vec![(0, 1, 0.1), (1, 2, 0.5)],
        };
        // Looking along +x from 100 units back: left is +y, up is +z.
        let view = View::new(0, Vec3::new(-100.0, 0.0, 0.0), 0.0, 0.0);
        let m = Affine3A::from_translation(Vec3::new(0.0, 0.0, 50.0));
        let quads = sprite.place(m, 1.0, &view, 0, 0.0, 255);
        let corners: Vec<[f32; 3]> = quads[0].iter().map(|v| v.position).collect();
        // Nudged one unit toward the view; u 0 on the view's left.
        assert_eq!(corners, [[-1.0, 8.0, 42.0], [-1.0, 8.0, 58.0], [-1.0, -8.0, 58.0], [-1.0, -8.0, 42.0]]);
        assert_eq!(quads[0][1].texcoord, [0.0, 0.0]);
        assert!(quads[1].iter().all(|v| v.position == [-1.0, 0.0, 50.0]));
        // Scene 1 plays its frames in turn and loops; a scene past the
        // last shows scene 0.
        let shown = |scene, t| sprite.place(m, 1.0, &view, scene, t, 255).iter().position(|q| q[0].position != q[2].position);
        assert_eq!([shown(1, 0.2), shown(1, 0.7), shown(1, 1.2), shown(9, 0.0)], [Some(1), Some(2), Some(1), Some(0)]);
        // Scaled by the entity's scale, faded by its alpha.
        let big = sprite.place(m, 2.0, &view, 0, 0.0, 128);
        assert_eq!((big[0][0].position, big[0][0].color[3]), ([-1.0, 16.0, 34.0], 128));
    }

    #[test]
    #[ignore = "needs ~/Rexuiz/data"]
    fn the_games_sprites_load_as_models() {
        let mut vfs = Vfs::new();
        vfs.mount_game_dir(&std::path::PathBuf::from(std::env::var("HOME").unwrap()).join("Rexuiz/data")).unwrap();
        for name in ["models/misc/chatbubble.spr", "models/sprites/10.spr32"] {
            let (shape, parts) = load_sprite(&vfs, name).unwrap();
            assert_eq!((shape.frames.len(), parts.len(), shape.scenes.len()), (1, 1, 1));
            assert!(parts[0].material.image.as_ref().is_some_and(|i| i.rgba.chunks(4).any(|p| p[3] == 255)));
            println!("{name}: {:?}", shape.frames[0]);
        }
    }

    #[test]
    fn frame_changes_fade_in() {
        let weights = |g: &FrameGroups, t: f64, interval: f64| g.blend(t, interval).map(|(scene, _, w)| (scene, (w * 1000.0).round() / 1000.0));
        // A new entity shows its frame alone.
        let mut g = FrameGroups::new(3, 10.0);
        assert_eq!(weights(&g, 10.5, 0.05), [(3, 1.0), (3, 0.0)]);
        // A change long after fades in over 0.1 s.
        g.see(5, 11.0);
        assert_eq!(weights(&g, 11.0, 0.05), [(5, 0.0), (3, 1.0)]);
        assert_eq!(weights(&g, 11.025, 0.05), [(5, 0.25), (3, 0.75)]);
        assert_eq!(weights(&g, 11.2, 0.05), [(5, 1.0), (3, 0.0)]);
        // A change soon after the last fades over the time between them;
        // a slow network frame stretches the longest fade.
        g.see(6, 11.04);
        assert_eq!(weights(&g, 11.06, 0.05), [(6, 0.5), (5, 0.5)]);
        let mut slow = FrameGroups::new(0, 0.0);
        slow.see(1, 1.0);
        assert_eq!(weights(&slow, 1.1, 0.2), [(1, 0.5), (0, 0.5)]);
        // Each group plays from its own start; seeing the same frame
        // changes nothing.
        g.see(6, 11.1);
        assert_eq!(g.blend(11.14, 0.05).map(|(_, t, _)| (t * 100.0).round()), [10.0, 14.0]);
    }

    #[test]
    fn your_body_shows_only_in_third_person() {
        assert!(!shown_in_world(RENDER_EXTERIORMODEL, false));
        assert!(shown_in_world(RENDER_EXTERIORMODEL, true));
        assert!(!shown_in_world(RENDER_VIEWMODEL, true));
        assert!(shown_in_world(0, false));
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
