//! GPU upload and drawing of a loaded map with wgpu.

use std::sync::Arc;

use bytemuck::{Pod, Zeroable};
use rexuiz_assets::image::Image;
use rexuiz_assets::shader::{texture_matrix, Blend, TcMod, IDENTITY};
use rexuiz_assets::bsp::Vertex;
use rexuiz_assets::{Map, Material, ModelPart};
use wgpu::util::DeviceExt;
use winit::window::Window;

#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
struct GpuVertex {
    position: [f32; 3],
    texcoord: [f32; 2],
    lightmap_coord: [f32; 2],
    color: [u8; 4],
    /// Turning point and speed (radians per second) of spinning models.
    pivot: [f32; 4],
    /// For dynamic lights; zero when unknown, which lights fully.
    normal: [f32; 3],
}

impl GpuVertex {
    /// A model's vertex as placed, not spinning.
    fn still(v: &Vertex) -> Self {
        Self { position: v.position, texcoord: v.texcoord, lightmap_coord: v.lightmap_coord, color: v.color, pivot: [0.0; 4], normal: v.normal }
    }
}

/// Dynamic lights drawn at once; more are left out.
pub const MAX_LIGHTS: usize = 32;

/// A dynamic light for [`Renderer::render`]: centre, radius in units and
/// colour (1 is full, more is brighter).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct DynamicLight {
    pub origin: glam::Vec3,
    pub radius: f32,
    pub color: glam::Vec3,
}

/// Speed of spinning items: the engine sets their yaw to 100 degrees per
/// second of game time (`EF_ROTATE` in DarkPlacesRM's `cl_main.c`).
const SPIN_SPEED: f32 = 100.0 * std::f32::consts::PI / 180.0;

/// Sends the vertices of model copies to the renderer's vertex buffer
/// ([`Renderer::vertex_sender`]); several threads may use it at once.
pub struct VertexSender<'a> {
    queue: &'a wgpu::Queue,
    vertex_buffer: &'a wgpu::Buffer,
    instance_parts: &'a [Vec<u32>],
}

impl VertexSender<'_> {
    /// Replace the vertices of copy `instance` by `parts`, as
    /// [`Renderer::update_instance`].
    pub fn send(&self, instance: usize, parts: &[Vec<Vertex>]) {
        let Some(firsts) = self.instance_parts.get(instance) else { return };
        for (&first, vertices) in firsts.iter().zip(parts) {
            // Straight into the memory the GPU copies from. One write for
            // all the parts of a frame was tried: slower, with long stalls.
            const SIZE: usize = std::mem::size_of::<GpuVertex>();
            let Some(bytes) = std::num::NonZeroU64::new((vertices.len() * SIZE) as u64) else { continue };
            let Some(mut to) = self.queue.write_buffer_with(self.vertex_buffer, u64::from(first) * SIZE as u64, bytes) else { continue };
            to.slice(..).into_chunks::<SIZE>().0.write_iter(vertices.iter().map(|v| bytemuck::cast::<GpuVertex, [u8; SIZE]>(GpuVertex::still(v))));
        }
    }
}

#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
struct TexUniform {
    /// The matrix; then, in the first row, 1 for a surface with a glow.
    rows: [[f32; 4]; 2],
}

impl TexUniform {
    fn new(m: [[f32; 3]; 2], glows: bool) -> Self {
        let [s, t] = m;
        Self { rows: [[s[0], s[1], s[2], f32::from(u8::from(glows))], [t[0], t[1], t[2], 0.0]] }
    }
}

/// A material on the GPU: one bind group per animation frame, and its own
/// texture transform buffer when the shader has `tcMod`s.
struct GpuMaterial {
    frames: Vec<wgpu::BindGroup>,
    frequency: f32,
    tc_mods: Vec<TcMod>,
    /// Its slot's offset in [`Renderer::transforms`] when the shader
    /// has `tcMod`s (else it binds the identity).
    transform: Option<u64>,
    /// Its images are not shrunk by picmip (`nopicmip`).
    full_size: bool,
    /// The light it gives off (`_glow`), the first frame's for an animation.
    glow: Option<wgpu::TextureView>,
    /// Its relief and gloss, when it has them and they are drawn.
    detail: Option<wgpu::BindGroup>,
    /// What a reflecting surface binds, when reflections are drawn: its
    /// relief, its [`MirrorUniform`], and with them the reflected world,
    /// once it has a texture.
    reflection: Option<Reflecting>,
}

#[derive(Clone)]
struct Reflecting {
    normal: wgpu::TextureView,
    numbers: wgpu::Buffer,
    group: Option<wgpu::BindGroup>,
}

/// A view drawn before the frame's own, to lay on surfaces of the world: a
/// `func_camera`'s or a mirror's ([`crate::mirror::view`]).
#[derive(Clone, Copy)]
pub struct SecondView {
    pub view_proj: glam::Mat4,
    /// The sky's: no translation.
    pub sky_view_proj: glam::Mat4,
    pub eye: glam::Vec3,
    /// The plane it is the reflection in: normal, then distance. `None` for
    /// a camera's view.
    pub mirror: Option<glam::Vec4>,
}

/// The images a material shows in turn: its frames, else its one image,
/// else the placeholder.
fn material_images(material: &Material) -> Vec<Image> {
    if material.frames.is_empty() { vec![material.image.clone().unwrap_or_else(placeholder)] } else { material.frames.clone() }
}

/// Whether a material's images keep their full size ([`GpuMaterial`]).
fn full_size(material: &Material) -> bool {
    material.info.as_ref().is_some_and(|i| i.no_picmip)
}

/// How much [`write_pieces`] sends at a time, in bytes.
const PIECE: usize = 4 << 20;

/// Fill `buffer` from its start, a piece at a time: one transfer of a map's
/// 160 to 200 MB of vertices took up to 1.9 s (Intel, Vulkan), depending on
/// its size; the same in pieces of 16 MB or less, under 0.1 s.
fn write_pieces(queue: &wgpu::Queue, buffer: &wgpu::Buffer, contents: &[u8]) {
    for (n, piece) in contents.chunks(PIECE).enumerate() {
        queue.write_buffer(buffer, (n * PIECE) as u64, piece);
    }
}

/// The room kept for more model copies, in bytes: a player's three
/// copies take about 0.5 MB of vertices.
const SPARE_VERTICES: u64 = 16 << 20;
const SPARE_INDICES: u64 = 4 << 20;

/// The bytes between two materials' slots in [`Renderer::transforms`]:
/// a [`TexUniform`] rounded up to the GPU's uniform offset alignment.
fn tc_slot(device: &wgpu::Device) -> u64 {
    let align = u64::from(device.limits().min_uniform_buffer_offset_alignment).max(1);
    (std::mem::size_of::<TexUniform>() as u64).div_ceil(align) * align
}

/// A material's texture matrix binding: its slot of `transforms`, or
/// `identity` for a material without `tcMod`s (`None`): the plain one, or
/// the one of surfaces that glow.
fn transform_binding<'a>(transforms: &'a wgpu::Buffer, identity: &'a [wgpu::Buffer; 2], offset: Option<u64>, glows: bool) -> wgpu::BindingResource<'a> {
    match offset {
        Some(offset) => wgpu::BindingResource::Buffer(wgpu::BufferBinding { buffer: transforms, offset, size: wgpu::BufferSize::new(std::mem::size_of::<TexUniform>() as u64) }),
        None => identity[usize::from(glows)].as_entire_binding(),
    }
}

impl GpuMaterial {
    fn frame(&self, time: f32) -> &wgpu::BindGroup {
        let n = self.frames.len();
        if n > 1 && self.frequency > 0.0 {
            &self.frames[((time * self.frequency).max(0.0) as usize) % n]
        } else {
            &self.frames[0]
        }
    }
}

#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
struct CameraUniform {
    view_proj: [[f32; 4]; 4],
    /// Overbright, lighting only, time, number of lights.
    params: [f32; 4],
    /// The colour controls' ramp, then saturation and ambient light.
    ramp: [f32; 4],
    extra: [f32; 4],
    /// The eye's position, for the armour aura (`fs_aura`).
    eye: [f32; 4],
    /// The plane reflected in (normal, distance), zero for none.
    mirror: [f32; 4],
    /// Per light: centre and radius, then colour.
    lights: [[f32; 8]; MAX_LIGHTS],
}

#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum Pass {
    /// [`Pass::Opaque`] and [`Pass::AlphaTest`] for a material with relief
    /// or gloss ([`GpuMaterial::detail`]). Not in a batch: chosen when drawn.
    OpaqueDetail,
    AlphaTestDetail,
    /// A reflecting surface ([`GpuMaterial::reflection`]), opaque or not.
    /// Chosen when drawn too.
    OpaqueMirror,
    Mirror,
    /// The opaque surfaces' depth alone, drawn first.
    Depth,
    Opaque,
    AlphaTest,
    /// Decals, on the opaque world and before other blended surfaces.
    Decal,
    Blend,
    Additive,
    /// The armour aura ([`AURA_MATERIAL`]), added light lit by its outline.
    Aura,
    Filter,
    /// A `dp_camera` surface: the view of its `func_camera`, drawn first
    /// into [`CameraTarget`] (DarkPlacesRM's `MATERIALFLAG_CAMERA`). Not
    /// drawn without a camera view ([`Renderer::set_camera_view`]).
    Camera,
}

/// Where a `dp_camera` view is drawn: a square of half the world's
/// smaller side, as DarkPlacesRM's `r_water_resolutionmultiplier` 0.5,
/// its texture laid on the surface by the surface's own coordinates.
struct CameraTarget {
    size: (u32, u32),
    /// Drawn into (multisampled when the world is), resolved into `color`.
    msaa: Option<wgpu::TextureView>,
    color: wgpu::TextureView,
    depth: wgpu::TextureView,
    /// `color` as a material, for the camera surfaces.
    group: wgpu::BindGroup,
}

/// The material name that draws with the aura's shader
/// (`fs_aura`): its vertex colour is the aura's colour.
pub const AURA_MATERIAL: &str = "rexuiz-rs/aura";

struct DrawBatch {
    pass: Pass,
    material: usize,
    /// Index into `lightmaps`; the last entry is the white lightmap.
    lightmap: usize,
    /// Index ranges, each with what decides whether it is drawn.
    parts: Vec<(std::ops::Range<u32>, Cull)>,
    /// Index ranges to draw this frame: visible parts, with neighbors merged.
    runs: Vec<std::ops::Range<u32>>,
    /// Position of this batch's runs in the indirect buffer, in draws.
    first_indirect: u32,
    /// Part of the first-person weapon: drawn in the front sixteenth of
    /// the depth range (`GL_DepthRange(0, 0.0625)` for `RENDER_VIEWMODEL`).
    view_model: bool,
    /// Back faces are not drawn: a world surface whose shader does not say
    /// `cull none` (Quake 3's default, `cull front` in its words). Map
    /// triangles are clockwise seen from their front, flat faces and
    /// patches alike. The black inside-out copy of a cel-shaded map's
    /// walls (`q3map_invert`, `_celshader`) only shows its outline so.
    one_sided: bool,
}

/// What a range of indices belongs to, for culling.
#[derive(Clone, Copy)]
enum Cull {
    /// A BSP face, by index.
    Face(u32),
    /// A model copy, numbered across all models in the order they are
    /// given to [`Renderer::new`], then by instance.
    Instance(u32),
}

/// A model loaded once and drawn at several places: `instances[i][p]` holds
/// the placed vertices of part `p` for instance `i`.
pub struct PlacedModel {
    pub parts: Vec<ModelPart>,
    pub instances: Vec<Instance>,
}

pub struct Instance {
    pub origin: [f32; 3],
    /// Spins around `origin`; the parts are then placed with yaw 0.
    pub spins: bool,
    /// Placed vertices of each part.
    pub parts: Vec<Vec<Vertex>>,
}

struct Sky {
    pipeline: wgpu::RenderPipeline,
    camera_buffer: wgpu::Buffer,
    camera_group: wgpu::BindGroup,
    vertex_buffer: wgpu::Buffer,
    index_buffer: wgpu::Buffer,
    sides: Vec<wgpu::BindGroup>,
    /// The sky's camera for a `dp_camera` view.
    camera_view_buffer: wgpu::Buffer,
    camera_view_group: wgpu::BindGroup,
}

/// Quake 3 sky box faces in `rt bk lf ft up dn` order. Each row gives, for
/// the X, Y and Z axes, which of (s, t, 1) to use, 1-based, negative to flip
/// (`st_to_vec` in the Quake 3 renderer).
const SKY_AXES: [[i32; 3]; 6] = [[3, -1, 2], [-3, 1, 2], [1, 3, 2], [-1, -3, 2], [-2, -1, 3], [2, -1, -3]];

/// Quality options fixed at startup, named after DarkPlacesRM's cvars.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Quality {
    /// Halve model and sky textures this many times (`gl_picmip`).
    pub picmip: u32,
    /// Halve map textures this many times (`gl_picmip_world`).
    pub picmip_world: u32,
    /// Use lightmaps; without them the map uses its vertex colors
    /// (`mod_q3bsp_nolightmaps 0`).
    pub lightmaps: bool,
    /// Draw the sky box (`r_sky`).
    pub sky: bool,
    /// Anisotropic filtering level, 1 to 16 (`gl_texture_anisotropy`,
    /// whose default is 1).
    pub anisotropy: u16,
    /// Multisampling of the world, 1 (off, the default), 2 or 4
    /// (`vid_samples`); a count the GPU cannot do falls back to 1.
    pub samples: u32,
    /// Shiny surfaces, on materials with a gloss image where the light's
    /// direction is known (`r_shadow_gloss`; off by default, unlike the
    /// game: it costs speed).
    pub gloss: bool,
    /// Surfaces with depth, on materials with a height image
    /// (`r_glsl_offsetmapping` with `r_glsl_offsetmapping_reliefmapping`).
    pub relief: bool,
    /// Water and mirrors reflect the world (`r_water`; [`crate::mirror`]).
    pub water: bool,
}

impl Quality {
    /// Whether materials are drawn with their relief or gloss images.
    pub fn detailed(&self) -> bool {
        self.gloss || self.relief
    }
}

impl Default for Quality {
    fn default() -> Self {
        Self { picmip: 0, picmip_world: 0, lightmaps: true, sky: true, anisotropy: 1, samples: 1, gloss: false, relief: false, water: false }
    }
}

/// Drawing options.
pub struct Settings {
    pub overbright: f32,
    pub lighting_only: bool,
    /// The colour controls.
    pub color: ColorControl,
    /// `r_ambient` (the game's 4), light added to every lit surface, in
    /// 64ths of full light.
    pub ambient: f32,
    /// `r_fxaa`: smooth the 3D view's edges ([`crate::upscale`]).
    pub fxaa: bool,
    /// `r_bloom`: bright parts glow ([`crate::bloom`]).
    pub bloom: bool,
    /// The motion and damage blur's opacity this frame, `None` when off
    /// ([`crate::motionblur`]).
    pub blur: Option<f32>,
    /// `r_viewscale`: the 3D view's resolution as a fraction of the
    /// window's (1, the default, draws at full size; see
    /// [`crate::upscale`]).
    pub viewscale: f32,
    /// Where the eye is this frame, for the armour aura.
    pub eye: glam::Vec3,
}

/// The shaders' colour curve (`grade`), shared by the world's and the
/// pictures' shaders.
pub const GRADE_WGSL: &str = r#"
// The colour controls (`ColorControl` in render.rs): saturation, then
// DarkPlaces' gamma ramp (`BuildGammaTable16`): t' = boost t / ((boost - 1)
// t + 1), then t'^(1 / gamma) times contrast plus brightness.
// `ramp`: 1 / gamma, contrast, brightness, boost; `saturation.x`.
fn grade(c: vec3<f32>, ramp: vec4<f32>, saturation: f32) -> vec3<f32> {
    // Neutral controls (the same for every pixel, so the branch is
    // cheap): only the clamp, without the per-pixel powers.
    if (all(ramp == vec4<f32>(1.0, 1.0, 0.0, 1.0)) && saturation == 1.0) {
        return clamp(c, vec3<f32>(0.0), vec3<f32>(1.0));
    }
    let y = dot(c, vec3<f32>(0.299, 0.587, 0.114));
    let t = clamp(mix(vec3<f32>(y), c, saturation), vec3<f32>(0.0), vec3<f32>(1.0));
    let boosted = ramp.w * t / ((ramp.w - 1.0) * t + 1.0);
    return clamp(pow(boosted, vec3<f32>(ramp.x)) * ramp.y + ramp.z, vec3<f32>(0.0), vec3<f32>(1.0));
}
"#;

/// DarkPlacesRM's colour controls: `r_glsl_saturation` (1), then the
/// gamma ramp (`BuildGammaTable16`) of `v_contrastboost` (1), `v_gamma`
/// (the game's 1.125), `v_contrast` (1) and `v_brightness` (0). They apply
/// to the world, the sky and the HUD.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ColorControl {
    pub gamma: f32,
    pub contrast: f32,
    pub brightness: f32,
    pub boost: f32,
    pub saturation: f32,
}

impl Default for ColorControl {
    fn default() -> Self {
        ColorControl { gamma: 1.0, contrast: 1.0, brightness: 0.0, boost: 1.0, saturation: 1.0 }
    }
}

impl ColorControl {
    /// The shaders' parameters: 1 / gamma (gamma at least 0.01),
    /// contrast, brightness, boost (at least 1); then saturation.
    pub fn uniform(&self) -> [[f32; 4]; 2] {
        [[1.0 / self.gamma.max(0.01), self.contrast, self.brightness, self.boost.max(1.0)], [self.saturation, 0.0, 0.0, 0.0]]
    }

    /// The curve on one colour, as the shaders compute it.
    #[cfg(test)]
    pub fn apply(&self, c: glam::Vec3) -> glam::Vec3 {
        let [r, s] = self.uniform();
        let y = c.dot(glam::Vec3::new(0.299, 0.587, 0.114));
        let t = (glam::Vec3::splat(y) + (c - y) * s[0]).clamp(glam::Vec3::ZERO, glam::Vec3::ONE);
        let boosted = r[3] * t / ((r[3] - 1.0) * t + 1.0);
        (boosted.powf(r[0]) * r[1] + r[2]).clamp(glam::Vec3::ZERO, glam::Vec3::ONE)
    }
}

/// The window's GPU: its surface, device and queue. It lives for the
/// whole run: a game's [`Renderer`] takes it and gives it back
/// ([`Renderer::into_gpu`]), so the menus keep drawing between games.
pub struct Gpu {
    /// Whether frames wait for the screen, and the ways of showing them
    /// the surface offers ([`present_mode`]).
    vsync: bool,
    present_modes: Vec<wgpu::PresentMode>,
    /// The next frame when [`Gpu::prepare`] got it ahead, and how long
    /// that took. First, to be dropped before its surface.
    prepared: Option<Frame>,
    prepare_wait: std::time::Duration,
    pub window: Arc<Window>,
    pub surface: wgpu::Surface<'static>,
    pub device: wgpu::Device,
    pub queue: wgpu::Queue,
    pub config: wgpu::SurfaceConfiguration,
    /// The adapter's name and backend, for the log.
    pub adapter_name: String,
    /// Whether indirect draws run on the GPU
    /// (`DownlevelFlags::INDIRECT_EXECUTION`).
    pub indirect_execution: bool,
    /// The multisample counts above 1 the frame's and the depth's formats
    /// allow (with a resolve), for [`Quality::samples`].
    pub multisample: Vec<u32>,
    /// What made the surface, to make it again ([`Gpu::recreate_surface`]).
    instance: wgpu::Instance,
    /// Where to save the next frame shown (`screenshot`), taken by
    /// [`Gpu::present`].
    pub screenshot: std::cell::Cell<Option<std::path::PathBuf>>,
    /// The textures uploaded ([`cached_texture`]), kept from a renderer
    /// to the next: a game built again on images that still live (the
    /// map editor's change) uploads nothing twice.
    textures: std::cell::RefCell<TextureCache>,
    /// The world's pipelines, kept the same way: they only change with the
    /// multisampling and the surface's format.
    pipelines: std::cell::RefCell<Option<Pipelines>>,
}

/// The pipelines of the world's passes, each two-sided then one-sided
/// (`true`), and the sky's, for a multisample count and frame format.
#[derive(Clone)]
struct Pipelines {
    made_for: (u32, wgpu::TextureFormat, [bool; 3]),
    world: Vec<(Pass, bool, wgpu::RenderPipeline)>,
    sky: wgpu::RenderPipeline,
    background: wgpu::RenderPipeline,
}

/// How frames are shown. Without `vsync`, full screen: at once, as
/// DarkPlaces (`vid_vsync 0`, it can tear). Mailbox kept nearly half the
/// frames waiting for the screen there (UHD 630, X11, 2560x1440 at 60 Hz:
/// 65 frames a second instead of 74, in steps of 16.7 ms). In a window,
/// where the desktop composes the frames, mailbox: showing at once gave
/// 30% fewer on the same computer. Else what the surface offers.
fn present_mode(vsync: bool, fullscreen: bool, offered: &[wgpu::PresentMode]) -> wgpu::PresentMode {
    use wgpu::PresentMode::{AutoNoVsync, AutoVsync, Immediate, Mailbox};
    if vsync {
        return AutoVsync;
    }
    let order = if fullscreen { [Immediate, Mailbox] } else { [Mailbox, Immediate] };
    order.into_iter().find(|m| offered.contains(m)).unwrap_or(AutoNoVsync)
}

/// A frame being drawn: the surface texture and a view of it.
pub struct Frame {
    pub texture: wgpu::SurfaceTexture,
    pub view: wgpu::TextureView,
}

/// Draws over a frame before it is shown (the menus): the GPU, the
/// encoder of the frame's commands and the frame's view.
pub type Overlay<'a> = &'a mut dyn FnMut(&Gpu, &mut wgpu::CommandEncoder, &wgpu::TextureView);

/// The graphics API the GPU is driven through: `viewer_graphics_api`,
/// read when the window opens (a change applies at the next start).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GraphicsApi {
    /// `auto` (the default): the system's modern API (Vulkan; Metal on
    /// macOS; on Windows Vulkan or DirectX 12), else OpenGL.
    Auto,
    /// `vulkan`.
    Vulkan,
    /// `metal`, macOS only.
    Metal,
    /// `dx12`, Windows only.
    Dx12,
    /// `gl`: OpenGL (OpenGL ES on Android), for GPUs or drivers without
    /// a working modern API. Slower: 25 to 35% fewer frames than Vulkan
    /// on a UHD 630, and its driver may force vsync.
    Gl,
}

impl GraphicsApi {
    /// The value of `viewer_graphics_api`; unknown ones are `Auto`.
    pub fn from_cvar(value: &str) -> Self {
        match value.trim().to_ascii_lowercase().as_str() {
            "vulkan" => Self::Vulkan,
            "metal" => Self::Metal,
            "dx12" => Self::Dx12,
            "gl" | "opengl" => Self::Gl,
            _ => Self::Auto,
        }
    }

    /// Its `viewer_graphics_api` value.
    pub fn cvar(self) -> &'static str {
        match self {
            Self::Auto => "auto",
            Self::Vulkan => "vulkan",
            Self::Metal => "metal",
            Self::Dx12 => "dx12",
            Self::Gl => "gl",
        }
    }

    /// Its name in the menu.
    pub fn label(self) -> &'static str {
        match self {
            Self::Auto => "Automatic",
            Self::Vulkan => "Vulkan",
            Self::Metal => "Metal",
            Self::Dx12 => "DirectX 12",
            Self::Gl => "OpenGL",
        }
    }

    /// The choices on this system.
    pub fn available() -> Vec<Self> {
        let mut out = vec![Self::Auto];
        if cfg!(target_os = "macos") {
            out.push(Self::Metal);
        } else {
            out.push(Self::Vulkan);
        }
        if cfg!(windows) {
            out.push(Self::Dx12);
        }
        out.push(Self::Gl);
        out
    }

    /// The backends to try, in order.
    fn attempts(self) -> Vec<wgpu::Backends> {
        match self {
            Self::Auto => vec![wgpu::Backends::PRIMARY, wgpu::Backends::GL],
            Self::Vulkan => vec![wgpu::Backends::VULKAN],
            Self::Metal => vec![wgpu::Backends::METAL],
            Self::Dx12 => vec![wgpu::Backends::DX12],
            Self::Gl => vec![wgpu::Backends::GL],
        }
    }
}

impl Gpu {
    /// Open the GPU for `window` through `api` (each of its backends in
    /// turn, the first that offers an adapter for the window): the
    /// high-performance adapter, a surface in a format without sRGB
    /// (Quake 3 lighting is computed in gamma space), presenting with or
    /// without `vsync`. `WGPU_BACKEND` still overrides the backends.
    pub fn new(window: Arc<Window>, vsync: bool, api: GraphicsApi) -> anyhow::Result<Self> {
        let mut failure = anyhow::anyhow!("no graphics backend to try");
        let mut opened = None;
        for backends in api.attempts() {
            let mut descriptor = wgpu::InstanceDescriptor::new_with_display_handle(Box::new(window.clone()));
            descriptor.backends = backends;
            let instance = wgpu::Instance::new(descriptor.with_env());
            let surface = match instance.create_surface(window.clone()) {
                Ok(s) => s,
                Err(e) => {
                    failure = e.into();
                    continue;
                }
            };
            match pollster::block_on(instance.request_adapter(&wgpu::RequestAdapterOptions {
                power_preference: wgpu::PowerPreference::HighPerformance,
                compatible_surface: Some(&surface),
                force_fallback_adapter: false,
                apply_limit_buckets: false,
            })) {
                Ok(adapter) => {
                    opened = Some((instance, surface, adapter));
                    break;
                }
                Err(e) => failure = e.into(),
            }
        }
        let Some((instance, surface, adapter)) = opened else { return Err(failure) };
        let adapter_name = format!("{} ({:?})", adapter.get_info().name, adapter.get_info().backend);
        // The format features beyond WebGPU's (2× multisampling, for
        // one), where the adapter has them: without them only 1 and 4
        // samples are allowed.
        let specific = adapter.features().contains(wgpu::Features::TEXTURE_ADAPTER_SPECIFIC_FORMAT_FEATURES);
        // BC1 to BC7 textures sampled as they are, where the GPU can
        // (nearly every desktop one): DDS and KTX2 files then take 4 to 8
        // times less memory. Elsewhere they are decoded to RGBA8.
        // ETC2 likewise on most phones, which lack BC.
        let bc = adapter.features() & (wgpu::Features::TEXTURE_COMPRESSION_BC | wgpu::Features::TEXTURE_COMPRESSION_ETC2);
        let flags = u8::from(bc.contains(wgpu::Features::TEXTURE_COMPRESSION_BC)) | u8::from(bc.contains(wgpu::Features::TEXTURE_COMPRESSION_ETC2)) << 1;
        BLOCK_FEATURES.store(flags, std::sync::atomic::Ordering::Relaxed);
        // The GPU's clock, for the frame profile alone.
        let timing = if crate::profile::Profile::from_env().enabled() && adapter.features().contains(crate::gputimes::FEATURES) { crate::gputimes::FEATURES } else { wgpu::Features::empty() };
        let (device, queue) = pollster::block_on(adapter.request_device(&wgpu::DeviceDescriptor {
            label: Some("rexuiz-viewer"),
            required_features: bc | timing | if specific { wgpu::Features::TEXTURE_ADAPTER_SPECIFIC_FORMAT_FEATURES } else { wgpu::Features::empty() },
            // The adapter's own largest buffer, not WebGPU's 256 MiB: a
            // map with a thousand models (coop's monsters) needs more
            // vertices than that in one buffer. Likewise its largest
            // texture, not 8192 pixels (high resolution texture packs).
            required_limits: wgpu::Limits {
                max_buffer_size: adapter.limits().max_buffer_size,
                max_texture_dimension_2d: adapter.limits().max_texture_dimension_2d,
                ..Default::default()
            },
            ..Default::default()
        }))?;

        let size = window.inner_size();
        let mut config = surface
            .get_default_config(&adapter, size.width.max(1), size.height.max(1))
            .ok_or_else(|| anyhow::anyhow!("the surface is not supported by the adapter"))?;
        // Quake 3 lighting is computed in gamma space, so avoid an sRGB target.
        let caps = surface.get_capabilities(&adapter);
        if let Some(format) = caps.formats.iter().find(|f| f.remove_srgb_suffix() == **f) {
            config.format = *format;
        }
        config.present_mode = present_mode(vsync, window.fullscreen().is_some(), &caps.present_modes);
        crate::compositor::bypass(&window, window.fullscreen().is_some());
        // Screenshots copy the frame out, where the surface allows it.
        if caps.usages.contains(wgpu::TextureUsages::COPY_SRC) {
            config.usage |= wgpu::TextureUsages::COPY_SRC;
        }
        surface.configure(&device, &config);
        let indirect_execution = adapter.get_downlevel_capabilities().flags.contains(wgpu::DownlevelFlags::INDIRECT_EXECUTION);
        let color = adapter.get_texture_format_features(config.format).flags;
        let depth = adapter.get_texture_format_features(DEPTH_FORMAT).flags;
        let multisample = [2, 4]
            .into_iter()
            .filter(|&n| (specific || n == 4) && color.sample_count_supported(n) && depth.sample_count_supported(n) && color.contains(wgpu::TextureFormatFeatureFlags::MULTISAMPLE_RESOLVE))
            .collect();
        Ok(Self { vsync, present_modes: caps.present_modes, prepared: None, prepare_wait: std::time::Duration::ZERO, window, surface, device, queue, config, adapter_name, indirect_execution, multisample, instance, screenshot: std::cell::Cell::new(None), textures: Default::default(), pipelines: Default::default() })
    }

    /// Make the surface again on the same window, at its size now: on
    /// Android the window's native surface goes while the app is in the
    /// background (`suspended`) and a new one comes when it returns.
    pub fn recreate_surface(&mut self) -> anyhow::Result<()> {
        self.prepared = None;
        self.surface = self.instance.create_surface(self.window.clone())?;
        let size = self.window.inner_size();
        if size.width > 0 && size.height > 0 {
            self.config.width = size.width;
            self.config.height = size.height;
        }
        self.surface.configure(&self.device, &self.config);
        Ok(())
    }

    /// Follow the window's new size (nothing for an empty one).
    pub fn resize(&mut self, width: u32, height: u32) {
        if width == 0 || height == 0 {
            return;
        }
        // A surface is not configured with a frame of it out.
        self.prepared = None;
        self.config.present_mode = present_mode(self.vsync, self.window.fullscreen().is_some(), &self.present_modes);
        crate::compositor::bypass(&self.window, self.window.fullscreen().is_some());
        self.config.width = width;
        self.config.height = height;
        self.surface.configure(&self.device, &self.config);
    }

    /// Wait for the next frame now, for [`Gpu::frame`] to give at once.
    /// The wait (a busy GPU, the screen with vsync) then comes before the
    /// mouse and the keys are read rather than between them and the
    /// drawing, where it showed every frame that much late. Nothing when
    /// one is ready; a surface to configure again is left to `frame`.
    pub fn prepare(&mut self) {
        if self.prepared.is_some() {
            return;
        }
        let start = std::time::Instant::now();
        if let wgpu::CurrentSurfaceTexture::Success(texture) = self.surface.get_current_texture() {
            let view = texture.texture.create_view(&Default::default());
            self.prepared = Some(Frame { texture, view });
        }
        self.prepare_wait = start.elapsed();
    }

    /// The next frame to draw, or `None` when the surface cannot give one
    /// now (it is then reconfigured for the window's size).
    pub fn frame(&mut self) -> Option<Frame> {
        if let Some(frame) = self.prepared.take() {
            return Some(frame);
        }
        let texture = match self.surface.get_current_texture() {
            wgpu::CurrentSurfaceTexture::Success(t) | wgpu::CurrentSurfaceTexture::Suboptimal(t) => t,
            wgpu::CurrentSurfaceTexture::Outdated | wgpu::CurrentSurfaceTexture::Lost => {
                let size = self.window.inner_size();
                self.resize(size.width, size.height);
                return None;
            }
            _ => return None,
        };
        let view = texture.texture.create_view(&Default::default());
        Some(Frame { texture, view })
    }

    /// Submit `encoder`'s commands and show `frame`; the frame is saved
    /// first when a screenshot was asked for ([`Gpu::screenshot`]).
    pub fn present(&self, mut encoder: wgpu::CommandEncoder, frame: Frame) {
        let shot = self.screenshot.take().map(|path| (path, self.copy_out(&mut encoder, &frame.texture.texture)));
        self.queue.submit([encoder.finish()]);
        if let Some((path, copy)) = shot {
            match copy {
                Some((buffer, row)) => self.save_copy(path, &buffer, row, frame.texture.texture.size()),
                None => eprintln!("screenshot: this surface cannot be copied"),
            }
        }
        self.window.pre_present_notify();
        self.queue.present(frame.texture);
    }

    /// Copy `texture` (the frame) into a buffer readable from the CPU, with
    /// its rows' length (a multiple of 256 bytes, as copies need); `None`
    /// when the surface cannot be a copy's source.
    fn copy_out(&self, encoder: &mut wgpu::CommandEncoder, texture: &wgpu::Texture) -> Option<(wgpu::Buffer, u32)> {
        if !self.config.usage.contains(wgpu::TextureUsages::COPY_SRC) {
            return None;
        }
        let size = texture.size();
        let row = (size.width * 4).div_ceil(256) * 256;
        let buffer = self.device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("screenshot"),
            size: u64::from(row) * u64::from(size.height),
            usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
            mapped_at_creation: false,
        });
        encoder.copy_texture_to_buffer(
            wgpu::TexelCopyTextureInfo { texture, mip_level: 0, origin: wgpu::Origin3d::ZERO, aspect: wgpu::TextureAspect::All },
            wgpu::TexelCopyBufferInfo { buffer: &buffer, layout: wgpu::TexelCopyBufferLayout { offset: 0, bytes_per_row: Some(row), rows_per_image: Some(size.height) } },
            size,
        );
        Some((buffer, row))
    }

    /// Wait for the copy, turn it into RGBA rows (BGRA surfaces swapped)
    /// and write `path` in a thread.
    fn save_copy(&self, path: std::path::PathBuf, buffer: &wgpu::Buffer, row: u32, size: wgpu::Extent3d) {
        let slice = buffer.slice(..);
        slice.map_async(wgpu::MapMode::Read, |_| {});
        if let Err(e) = self.device.poll(wgpu::PollType::wait_indefinitely()) {
            eprintln!("screenshot: {e}");
            return;
        }
        let data = match slice.get_mapped_range() {
            Ok(data) => data,
            Err(e) => {
                eprintln!("screenshot: {e}");
                return;
            }
        };
        let bgra = matches!(self.config.format, wgpu::TextureFormat::Bgra8Unorm | wgpu::TextureFormat::Bgra8UnormSrgb);
        let width = size.width as usize * 4;
        let mut rgba = Vec::with_capacity(width * size.height as usize);
        for y in 0..size.height as usize {
            let line = &data[y * row as usize..][..width];
            rgba.extend(line.chunks_exact(4).flat_map(|p| if bgra { [p[2], p[1], p[0], 255] } else { [p[0], p[1], p[2], 255] }));
        }
        drop(data);
        buffer.unmap();
        std::thread::spawn(move || match rexuiz_assets::image::save(&path, size.width, size.height, &rgba) {
            Ok(()) => println!("Wrote {}", path.display()),
            Err(e) => eprintln!("screenshot: {e:#}"),
        });
    }
}

pub struct Renderer {
    gpu: Gpu,
    device: wgpu::Device,
    queue: wgpu::Queue,
    depth: wgpu::TextureView,
    /// The world's sample count (1: no multisampling).
    samples: u32,
    /// The multisampled colour the world is drawn into before its resolve,
    /// with its size; made at the first frame.
    msaa: Option<((u32, u32), wgpu::TextureView)>,
    camera_buffer: wgpu::Buffer,
    camera_group: wgpu::BindGroup,
    /// The camera of a `dp_camera` view, drawn before the world.
    camera_view_buffer: wgpu::Buffer,
    camera_view_group: wgpu::BindGroup,
    /// The `func_camera` view this frame: view-projection, the sky's,
    /// and the eye ([`Renderer::set_camera_view`]).
    camera_view: Option<SecondView>,
    camera_target: Option<CameraTarget>,
    clamp: wgpu::Sampler,
    /// Each pass's pipeline, two-sided (false) and one-sided (true).
    pipelines: Vec<(Pass, bool, wgpu::RenderPipeline)>,
    vertex_buffer: wgpu::Buffer,
    /// Vertices of each moving brush model: first vertex and the model's
    /// vertices as stored in the map, to transform when it moves.
    movers: Vec<(u32, Vec<GpuVertex>)>,
    /// First vertex of each part of each model copy, in instance order,
    /// to replace the vertices of animated copies.
    instance_parts: Vec<Vec<u32>>,
    /// The bytes of the vertex and index buffers in use, the rest room for
    /// more copies.
    vertices_used: u64,
    indices_used: u64,
    index_buffer: wgpu::Buffer,
    materials: Vec<GpuMaterial>,
    lightmaps: Vec<wgpu::BindGroup>,
    batches: Vec<DrawBatch>,
    sky: Option<Sky>,
    /// Black where nothing else is drawn, without a sky
    /// ([`Renderer::draw_background`]).
    background: wgpu::RenderPipeline,
    white_lightmap: usize,
    /// One indexed draw per visible run, used by `multi_draw_indexed_indirect`
    /// when the device supports indirect drawing; `None` otherwise.
    indirect: Option<wgpu::Buffer>,
    pub visible_triangles: usize,
    /// How long the last [`Renderer::render`] waited for the screen's
    /// next image (`get_current_texture`): with vsync or a busy GPU, the
    /// time the GPU took on the frames before ([`crate::profile`]).
    pub acquire_wait: std::time::Duration,
    /// The parts of the last [`Renderer::render`] after that wait, for
    /// the frame profile: name and time.
    pub draw_parts: Vec<(&'static str, std::time::Duration)>,
    /// The passes' times on the GPU, for the frame profile.
    gpu_times: Option<crate::gputimes::GpuTimes>,
    /// The HUD's pictures.
    overlay: crate::overlay::Overlay,
    /// The world at a lower resolution (`r_viewscale`).
    upscale: crate::upscale::Upscale,
    bloom: crate::bloom::Bloom,
    /// Each model's parts' materials (in `materials`), in the order given
    /// to [`Renderer::new`]; `None` for a part not drawn.
    model_materials: Vec<Vec<Option<usize>>>,
    /// What [`Renderer::paint_part`] needs to rebuild a material.
    material_layout: wgpu::BindGroupLayout,
    /// What a surface that gives off no light binds as its glow.
    dark: wgpu::TextureView,
    detail_layout: wgpu::BindGroupLayout,
    repeat: wgpu::Sampler,
    identity: [wgpu::Buffer; 2],
    /// The `tcMod` materials' texture matrices, one slot each (aligned
    /// for a uniform binding), written in one go when some moved: one
    /// write per material and frame took 0.5 ms with 140 of them.
    transforms: wgpu::Buffer,
    /// What `transforms` holds, as last written.
    transforms_data: Vec<u8>,
    picmip: u32,
    /// The textures uploaded, shared by the materials whose images share
    /// their pixels ([`cached_texture`]).
    textures: std::cell::RefCell<TextureCache>,
    /// Paints the models' textures in the players' colours, for the
    /// materials, by number.
    painter: Painter<usize, wgpu::TextureView>,
}

/// The GPU textures by their pixels' address, mipmaps and halvings, with
/// a weak reference to the pixels: an entry whose pixels were freed (their
/// address may be another image's now) is never used.
type TextureCache = std::collections::HashMap<(usize, bool, u32), (std::sync::Weak<Vec<u8>>, wgpu::TextureView)>;

/// [`upload_texture`] once per pixel buffer: the many models of a server
/// that use one texture (their images sharing their pixels, see
/// `rexuiz_assets::image::load`) share its GPU copy too.
fn cached_texture(cache: &mut TextureCache, device: &wgpu::Device, queue: &wgpu::Queue, image: &Image, mipmaps: bool, skip: u32) -> wgpu::TextureView {
    let key = (std::sync::Arc::as_ptr(&image.rgba) as usize, mipmaps, skip);
    if let Some((pixels, view)) = cache.get(&key)
        && pixels.strong_count() > 0
    {
        return view.clone();
    }
    // Dropped entries go at times: the map stays as large as what lives.
    if cache.len() >= 4096 {
        cache.retain(|_, (pixels, _)| pixels.strong_count() > 0);
    }
    let view = upload_texture(device, queue, image, mipmaps, skip);
    cache.insert(key, (std::sync::Arc::downgrade(&image.rgba), view.clone()));
    view
}

use crate::painter::{Paint, Painter};

const DEPTH_FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::Depth32Float;
const SKY_COLOR: wgpu::Color = wgpu::Color::BLACK;

/// Halve an RGBA8 image with a 2x2 box filter. Odd sizes repeat the last
/// row or column.
fn downsample(image: &Image) -> Image {
    let (w, h) = (image.width.max(2) / 2, image.height.max(2) / 2);
    let stride = image.width as usize * 4;
    let row = |y: u32| &image.rgba[y.min(image.height - 1) as usize * stride..][..stride];
    let mut rgba = Vec::with_capacity((w * h * 4) as usize);
    for y in 0..h {
        let (above, below) = (row(2 * y), row(2 * y + 1));
        if image.width >= 2 {
            for (a, b) in above.chunks_exact(8).zip(below.chunks_exact(8)) {
                let mean = |c: usize| ((u32::from(a[c]) + u32::from(a[c + 4]) + u32::from(b[c]) + u32::from(b[c + 4]) + 2) / 4) as u8;
                rgba.extend_from_slice(&[mean(0), mean(1), mean(2), mean(3)]);
            }
        } else {
            // One column: it stands for both.
            rgba.extend((0..4).map(|c| ((2 * (u32::from(above[c]) + u32::from(below[c])) + 2) / 4) as u8));
        }
    }
    Image { width: w, height: h, rgba: std::sync::Arc::new(rgba), compressed: None }
}

/// Upload `image` as a texture, with its mipmaps when asked. `skip` drops
/// the largest levels first, like DarkPlacesRM's picmip; a texture never
/// gets smaller than 1x1.
fn upload_texture(device: &wgpu::Device, queue: &wgpu::Queue, image: &Image, mipmaps: bool, skip: u32) -> wgpu::TextureView {
        if let Some(view) = upload_blocks(device, queue, image, mipmaps, skip) {
            return view;
        }
        let mut first = image.clone();
        for _ in 0..skip {
            if first.width == 1 && first.height == 1 {
                break;
            }
            first = downsample(&first);
        }
        let image = &first;
        let mut levels = vec![image.clone()];
        while mipmaps && levels.last().is_some_and(|l| l.width > 1 || l.height > 1) {
            levels.push(downsample(levels.last().unwrap()));
        }
        let texture = device.create_texture(&wgpu::TextureDescriptor {
            label: None,
            size: wgpu::Extent3d { width: image.width, height: image.height, depth_or_array_layers: 1 },
            mip_level_count: levels.len() as u32,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::Rgba8Unorm,
            usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
            view_formats: &[],
        });
        for (level, data) in levels.iter().enumerate() {
            queue.write_texture(
                wgpu::TexelCopyTextureInfo {
                    texture: &texture,
                    mip_level: level as u32,
                    origin: wgpu::Origin3d::ZERO,
                    aspect: wgpu::TextureAspect::All,
                },
                &data.rgba,
                wgpu::TexelCopyBufferLayout {
                    offset: 0,
                    bytes_per_row: Some(data.width * 4),
                    rows_per_image: Some(data.height),
                },
                wgpu::Extent3d { width: data.width, height: data.height, depth_or_array_layers: 1 },
            );
        }
        texture.create_view(&wgpu::TextureViewDescriptor::default())
    }

/// Upload the blocks of a compressed image ([`Image::blocks`]) as they
/// are, when the GPU samples their format; `None` otherwise, and when the
/// level picmip starts from is missing or not a whole number of blocks
/// (a GPU needs that), for [`upload_texture`] to send the pixels. The file's
/// own mipmaps are used, as many as it has (DarkPlacesRM's DDS loading);
/// without mipmaps asked, only the first level.
fn upload_blocks(device: &wgpu::Device, queue: &wgpu::Queue, image: &Image, mipmaps: bool, skip: u32) -> Option<wgpu::TextureView> {
    use rexuiz_assets::compressed::{BlockFormat, level_size, mip_size};
    let blocks = image.blocks()?;
    let needed = match blocks.format {
        BlockFormat::Etc2Rgb | BlockFormat::Etc2Rgba => wgpu::Features::TEXTURE_COMPRESSION_ETC2,
        _ => wgpu::Features::TEXTURE_COMPRESSION_BC,
    };
    if !device.features().contains(needed) || !blocks.format.uploadable() {
        return None;
    }
    // Picmip: start lower, keeping at least one level.
    let first = (skip as usize).min(blocks.levels.len() - 1);
    let (width, height) = mip_size(blocks.width, blocks.height, first);
    if width % 4 != 0 || height % 4 != 0 {
        return None;
    }
    let levels = &blocks.levels[first..if mipmaps { blocks.levels.len() } else { first + 1 }];
    let format = match blocks.format {
        BlockFormat::Bc1 => wgpu::TextureFormat::Bc1RgbaUnorm,
        BlockFormat::Bc2 => wgpu::TextureFormat::Bc2RgbaUnorm,
        BlockFormat::Bc3 => wgpu::TextureFormat::Bc3RgbaUnorm,
        BlockFormat::Bc7 => wgpu::TextureFormat::Bc7RgbaUnorm,
        BlockFormat::Etc2Rgb => wgpu::TextureFormat::Etc2Rgb8Unorm,
        BlockFormat::Etc2Rgba => wgpu::TextureFormat::Etc2Rgba8Unorm,
        BlockFormat::Bc4 | BlockFormat::Bc5 => return None,
    };
    let texture = device.create_texture(&wgpu::TextureDescriptor {
        label: None,
        size: wgpu::Extent3d { width, height, depth_or_array_layers: 1 },
        mip_level_count: levels.len() as u32,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format,
        usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
        view_formats: &[],
    });
    for (level, data) in levels.iter().enumerate() {
        let (w, h) = mip_size(width, height, level);
        let (across, down) = (w.div_ceil(4), h.div_ceil(4));
        debug_assert_eq!(data.len(), level_size(blocks.format, w, h));
        queue.write_texture(
            wgpu::TexelCopyTextureInfo { texture: &texture, mip_level: level as u32, origin: wgpu::Origin3d::ZERO, aspect: wgpu::TextureAspect::All },
            data,
            wgpu::TexelCopyBufferLayout { offset: 0, bytes_per_row: Some(across * blocks.format.block_bytes() as u32), rows_per_image: Some(down) },
            // Small levels are copied whole blocks (their physical size).
            wgpu::Extent3d { width: across * 4, height: down * 4, depth_or_array_layers: 1 },
        );
    }
    Some(texture.create_view(&wgpu::TextureViewDescriptor::default()))
}

/// The block compression features of the GPU opened last: 1 BC, 2 ETC2.
static BLOCK_FEATURES: std::sync::atomic::AtomicU8 = std::sync::atomic::AtomicU8::new(0);

/// The block formats to compress textures to on the GPU in use: BC where
/// it samples them (desktop GPUs), else ETC2 (phones), else none.
/// `preferred` (`viewer_texture_compression_format`: `bc` or `etc2`; `auto`
/// or anything else for this order) picks one of the two when the GPU has
/// both.
pub fn compression_target(preferred: &str) -> Option<rexuiz_assets::compressed::Target> {
    use rexuiz_assets::compressed::Target;
    let flags = BLOCK_FEATURES.load(std::sync::atomic::Ordering::Relaxed);
    let (bc, etc2) = (flags & 1 != 0, flags & 2 != 0);
    match (preferred, bc, etc2) {
        ("etc2", _, true) => Some(Target::Etc2),
        (_, true, _) => Some(Target::Bc),
        (_, false, true) => Some(Target::Etc2),
        _ => None,
    }
}

fn placeholder() -> Image {
    // Magenta and black checkerboard, the usual sign of a missing texture.
    let rgba = [[255, 0, 255, 255], [0, 0, 0, 255], [0, 0, 0, 255], [255, 0, 255, 255]].concat();
    Image { width: 2, height: 2, rgba: std::sync::Arc::new(rgba), compressed: None }
}

impl Renderer {
    /// The renderer of `map` and the model copies `models` on `gpu`. On
    /// an error the GPU comes back with it (boxed: it is large).
    pub fn new(gpu: Gpu, map: &Map, models: &[PlacedModel], quality: Quality, mover_models: &[usize]) -> Result<Self, (Box<Gpu>, anyhow::Error)> {
        match Self::build(&gpu, map, models, quality, mover_models) {
            Ok(build) => Ok(build(gpu)),
            Err(e) => Err((Box::new(gpu), e)),
        }
    }

    /// Give the GPU back, for the menus or the next game.
    /// The GPU drawn on, to make its surface again.
    pub fn gpu_mut(&mut self) -> &mut Gpu {
        &mut self.gpu
    }

    pub fn into_gpu(self) -> Gpu {
        *self.gpu.textures.borrow_mut() = self.textures.into_inner();
        self.gpu
    }

    /// The adapter's name and backend.
    pub fn adapter_name(&self) -> &str {
        &self.gpu.adapter_name
    }

    /// Everything but the GPU, finished once the GPU is moved in.
    fn build(gpu: &Gpu, map: &Map, models: &[PlacedModel], quality: Quality, mover_models: &[usize]) -> anyhow::Result<impl FnOnce(Gpu) -> Self + use<>> {
        let mut times = crate::LoadTimes::new();
        let (device, queue, config) = (gpu.device.clone(), gpu.queue.clone(), gpu.config.clone());
        let samples = if gpu.multisample.contains(&quality.samples) { quality.samples } else { 1 };
        let depth = Self::create_depth(&device, &config, samples);

        let camera_buffer = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("camera"),
            size: std::mem::size_of::<CameraUniform>() as u64,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let camera_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("camera"),
            entries: &[wgpu::BindGroupLayoutEntry {
                binding: 0,
                visibility: wgpu::ShaderStages::VERTEX_FRAGMENT,
                ty: wgpu::BindingType::Buffer {
                    ty: wgpu::BufferBindingType::Uniform,
                    has_dynamic_offset: false,
                    min_binding_size: None,
                },
                count: None,
            }],
        });
        let camera_group = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("camera"),
            layout: &camera_layout,
            entries: &[wgpu::BindGroupEntry { binding: 0, resource: camera_buffer.as_entire_binding() }],
        });
        let camera_view_buffer = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("camera view"),
            size: std::mem::size_of::<CameraUniform>() as u64,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let camera_view_group = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("camera view"),
            layout: &camera_layout,
            entries: &[wgpu::BindGroupEntry { binding: 0, resource: camera_view_buffer.as_entire_binding() }],
        });
        let texture_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("texture"),
            entries: &[
                wgpu::BindGroupLayoutEntry {
                    binding: 0,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Texture {
                        sample_type: wgpu::TextureSampleType::Float { filterable: true },
                        view_dimension: wgpu::TextureViewDimension::D2,
                        multisampled: false,
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 1,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
                    count: None,
                },
                // Where a lightmap's light comes from; alpha 0 when unknown.
                wgpu::BindGroupLayoutEntry {
                    binding: 2,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Texture {
                        sample_type: wgpu::TextureSampleType::Float { filterable: true },
                        view_dimension: wgpu::TextureViewDimension::D2,
                        multisampled: false,
                    },
                    count: None,
                },
            ],
        });

        let detail_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("relief and gloss"),
            entries: &[0, 1, 2].map(|binding| wgpu::BindGroupLayoutEntry {
                binding,
                visibility: wgpu::ShaderStages::FRAGMENT,
                ty: if binding < 2 {
                    wgpu::BindingType::Texture { sample_type: wgpu::TextureSampleType::Float { filterable: true }, view_dimension: wgpu::TextureViewDimension::D2, multisampled: false }
                } else {
                    wgpu::BindingType::Buffer { ty: wgpu::BufferBindingType::Uniform, has_dynamic_offset: false, min_binding_size: None }
                },
                count: None,
            }),
        });
        let material_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("material"),
            entries: &[
                wgpu::BindGroupLayoutEntry {
                    binding: 0,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Texture {
                        sample_type: wgpu::TextureSampleType::Float { filterable: true },
                        view_dimension: wgpu::TextureViewDimension::D2,
                        multisampled: false,
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 1,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 2,
                    visibility: wgpu::ShaderStages::VERTEX_FRAGMENT,
                    ty: wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Uniform,
                        has_dynamic_offset: false,
                        min_binding_size: None,
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 3,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Texture {
                        sample_type: wgpu::TextureSampleType::Float { filterable: true },
                        view_dimension: wgpu::TextureViewDimension::D2,
                        multisampled: false,
                    },
                    count: None,
                },
            ],
        });
        let identity = [false, true].map(|glows| {
            device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
                label: Some("identity transform"),
                contents: bytemuck::bytes_of(&TexUniform::new(IDENTITY, glows)),
                usage: wgpu::BufferUsages::UNIFORM,
            })
        });

        let repeat = device.create_sampler(&wgpu::SamplerDescriptor {
            label: Some("repeat"),
            address_mode_u: wgpu::AddressMode::Repeat,
            address_mode_v: wgpu::AddressMode::Repeat,
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            mipmap_filter: wgpu::MipmapFilterMode::Linear,
            anisotropy_clamp: quality.anisotropy,
            ..Default::default()
        });
        let clamp = device.create_sampler(&wgpu::SamplerDescriptor {
            label: Some("clamp"),
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            ..Default::default()
        });

        times.part("layouts");
        // The GPU's uploads whose images live still.
        let mut kept = std::mem::take(&mut *gpu.textures.borrow_mut());
        kept.retain(|_, (pixels, _)| pixels.strong_count() > 0);
        let textures = std::cell::RefCell::new(kept);
        let upload_reduced = |image: &Image, mipmaps: bool, skip: u32| cached_texture(&mut textures.borrow_mut(), &device, &queue, image, mipmaps, skip);
        let upload = |image: &Image, mipmaps: bool| upload_reduced(image, mipmaps, 0);
        let lightmap_group = |view: &wgpu::TextureView, directions: &wgpu::TextureView| {
            device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: None,
                layout: &texture_layout,
                entries: &[
                    wgpu::BindGroupEntry { binding: 0, resource: wgpu::BindingResource::TextureView(view) },
                    wgpu::BindGroupEntry { binding: 1, resource: wgpu::BindingResource::Sampler(&clamp) },
                    wgpu::BindGroupEntry { binding: 2, resource: wgpu::BindingResource::TextureView(directions) },
                ],
            })
        };
        // One slot per material with `tcMod`s, the map's and the models'.
        let tc_count = map.materials.iter().chain(models.iter().flat_map(|m| m.parts.iter().map(|p| &p.material))).filter(|m| m.info.as_ref().is_some_and(|i| !i.tc_mods.is_empty())).count();
        let transforms = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("tcMod matrices"),
            size: tc_count.max(1) as u64 * tc_slot(&device),
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let tc_next = std::cell::Cell::new(0u64);
        let dark = upload(&Image { width: 1, height: 1, rgba: std::sync::Arc::new(vec![0, 0, 0, 255]), compressed: None }, false);
        let material_group = |view: &wgpu::TextureView, glow: Option<&wgpu::TextureView>, sampler: &wgpu::Sampler, transform: wgpu::BindingResource| {
            device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: None,
                layout: &material_layout,
                entries: &[
                    wgpu::BindGroupEntry { binding: 0, resource: wgpu::BindingResource::TextureView(view) },
                    wgpu::BindGroupEntry { binding: 1, resource: wgpu::BindingResource::Sampler(sampler) },
                    wgpu::BindGroupEntry { binding: 2, resource: transform },
                    wgpu::BindGroupEntry { binding: 3, resource: wgpu::BindingResource::TextureView(glow.unwrap_or(&dark)) },
                ],
            })
        };

        let pass_for = |material: &Material| {
            if material.hidden() {
                return None;
            }
            if material.name == AURA_MATERIAL {
                return Some(Pass::Aura);
            }
            let info = material.info.as_ref();
            if info.is_some_and(|i| i.camera) {
                return Some(Pass::Camera);
            }
            Some(match info.map(|i| i.blend).unwrap_or_default() {
                Blend::Opaque if info.is_some_and(|i| i.alpha_test) => Pass::AlphaTest,
                Blend::Opaque => Pass::Opaque,
                Blend::Alpha => Pass::Blend,
                Blend::Additive => Pass::Additive,
                Blend::Multiply => Pass::Filter,
                Blend::InverseModulate => Pass::Decal,
            })
        };
        let pixel = |rgba: [u8; 4]| Image { width: 1, height: 1, rgba: std::sync::Arc::new(rgba.to_vec()), compressed: None };
        let (flat, dull) = (upload(&pixel([128, 128, 255, 255]), false), upload(&pixel([0; 4]), false));
        let detail_group = |material: &Material, picmip: u32| {
            let detail = &material.detail;
            let wanted = (quality.gloss || quality.relief) && matches!(pass_for(material), Some(Pass::Opaque | Pass::AlphaTest));
            if !wanted || detail.normal.is_none() && detail.gloss.is_none() {
                return None;
            }
            let (gloss, mut relief) = material.info.as_ref().map_or(([1.0; 2], [1.0, 0.0]), |i| (i.gloss, i.relief));
            // Normals without heights: no depth.
            if !detail.normal.as_ref().is_some_and(|n| n.rgba.chunks_exact(4).any(|p| p[3] != 255)) {
                relief[0] = 0.0;
            }
            let numbers = device.create_buffer_init(&wgpu::util::BufferInitDescriptor { label: Some("relief and gloss"), contents: bytemuck::bytes_of(&[gloss[0], gloss[1], relief[0], relief[1]]), usage: wgpu::BufferUsages::UNIFORM });
            let view = |image: &Option<Image>, other: &wgpu::TextureView| image.as_ref().map_or_else(|| other.clone(), |i| upload_reduced(i, true, picmip));
            Some(device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some("relief and gloss"),
                layout: &detail_layout,
                entries: &[
                    wgpu::BindGroupEntry { binding: 0, resource: wgpu::BindingResource::TextureView(&view(&detail.normal, &flat)) },
                    wgpu::BindGroupEntry { binding: 1, resource: wgpu::BindingResource::TextureView(&view(&detail.gloss, &dull)) },
                    wgpu::BindGroupEntry { binding: 2, resource: numbers.as_entire_binding() },
                ],
            }))
        };
        let reflecting = |material: &Material| {
            let r = material.info.as_ref().and_then(|i| i.reflection).filter(|_| quality.water)?;
            let [low, high] = r.water.unwrap_or([r.amount; 2]);
            // `r_water_reflectdistort` 0.01.
            let numbers = [[low, high - low, r.distortion * 0.01, r.alpha], [r.color[0], r.color[1], r.color[2], f32::from(u8::from(r.water.is_some()))]];
            Some(Reflecting {
                normal: material.detail.normal.as_ref().map_or_else(|| flat.clone(), |n| upload(n, true)),
                numbers: device.create_buffer_init(&wgpu::util::BufferInitDescriptor { label: Some("reflection"), contents: bytemuck::bytes_of(&numbers), usage: wgpu::BufferUsages::UNIFORM }),
                group: None,
            })
        };
        let gpu_material = |material: &Material, picmip: u32| {
            let tc_mods = material.info.as_ref().map(|i| i.tc_mods.clone()).unwrap_or_default();
            let transform = (!tc_mods.is_empty()).then(|| {
                let offset = tc_next.get();
                tc_next.set(offset + tc_slot(&device));
                offset
            });
            let binding = || transform_binding(&transforms, &identity, transform, !material.glows.is_empty());
            let full_size = full_size(material);
            let picmip = if full_size { 0 } else { picmip };
            let glows: Vec<_> = material.glows.iter().map(|glow| glow.as_ref().map(|image| upload_reduced(image, true, picmip))).collect();
            let glow = |n: usize| glows.get(n).and_then(Option::as_ref);
            GpuMaterial {
                full_size,
                frames: material_images(material).iter().enumerate().map(|(n, image)| material_group(&upload_reduced(image, true, picmip), glow(n), &repeat, binding())).collect(),
                glow: glow(0).cloned(),
                frequency: material.info.as_ref().map_or(0.0, |i| i.anim_frequency),
                tc_mods,
                transform,
                detail: detail_group(material, picmip),
                reflection: reflecting(material),
            }
        };
        let mut materials: Vec<GpuMaterial> = map.materials.iter().map(|m| gpu_material(m, quality.picmip_world)).collect();
        times.part("map textures");
        let white = Image { width: 1, height: 1, rgba: std::sync::Arc::new(vec![255; 4]), compressed: None };
        let map_lightmaps: &[Image] = if quality.lightmaps { &map.lightmaps } else { &[] };
        let mut lightmaps: Vec<_> = map_lightmaps
            .iter()
            .enumerate()
            .map(|(i, l)| {
                let directions = map_lightmaps.get(i + 1).filter(|_| map.deluxe && i % 2 == 0 && quality.detailed());
                lightmap_group(&upload(l, false), &directions.map_or_else(|| dull.clone(), |d| upload(d, false)))
            })
            .collect();
        let white_lightmap = lightmaps.len();
        lightmaps.push(lightmap_group(&upload(&white, false), &dull));

        times.part("lightmaps");
        // Lightmapped faces get a white vertex color so that the shader can
        // multiply both terms; vertex-lit faces keep their color.
        let mut lightmapped = vec![false; map.world.vertices.len()];
        for (face, range) in map.bsp.faces.iter().zip(&map.world.face_ranges) {
            if face.lightmap >= 0 && (face.lightmap as usize) < map_lightmaps.len() {
                for &i in &map.world.indices[range.start as usize..range.end as usize] {
                    lightmapped[i as usize] = true;
                }
            }
        }
        let gpu_vertex = |v: &Vertex, lit: bool| GpuVertex {
            position: v.position,
            texcoord: v.texcoord,
            lightmap_coord: v.lightmap_coord,
            color: if lit { [255, 255, 255, v.color[3]] } else { v.color },
            pivot: [0.0; 4],
            normal: v.normal,
        };
        let mut vertices: Vec<GpuVertex> =
            map.world.vertices.iter().zip(&lightmapped).map(|(v, &lit)| gpu_vertex(v, lit)).collect();
        let mut all_indices = map.world.indices.clone();

        let mut batches: Vec<DrawBatch> = map
            .world
            .batches
            .iter()
            .zip(&map.world.batch_faces)
            .filter_map(|(b, faces)| {
                let pass = pass_for(map.materials.get(b.shader)?)?;
                let lightmap = usize::try_from(b.lightmap).ok().filter(|&l| l < map_lightmaps.len()).unwrap_or(white_lightmap);
                let parts = faces.iter().map(|&f| (map.world.face_ranges[f as usize].clone(), Cull::Face(f))).collect();
                let material = map.materials.get(b.shader)?;
                // Autosprites turn to the camera in the vertex shader, so
                // their winding is not the map's.
                let one_sided = material.info.as_ref().is_some_and(|i| !i.two_sided && !i.autosprite);
                Some(DrawBatch { pass, material: b.shader, lightmap, parts, runs: Vec::new(), first_indirect: 0, view_model: false, one_sided })
            })
            .collect();

        // Each model part becomes one batch holding all its copies.
        let mut first_instance = 0u32;
        let instance_count: usize = models.iter().map(|m| m.instances.len()).sum();
        let mut instance_parts: Vec<Vec<u32>> = vec![Vec::new(); instance_count];
        let mut model_materials: Vec<Vec<Option<usize>>> = Vec::with_capacity(models.len());
        for model in models {
            model_materials.push(vec![None; model.parts.len()]);
            for (p, part) in model.parts.iter().enumerate() {
                let Some(pass) = pass_for(&part.material) else { continue };
                let material = materials.len();
                model_materials.last_mut().unwrap()[p] = Some(material);
                materials.push(gpu_material(&part.material, quality.picmip));
                let mut parts = Vec::with_capacity(model.instances.len());
                for (n, instance) in model.instances.iter().enumerate() {
                    let base = vertices.len() as u32;
                    let o = instance.origin;
                    let pivot = [o[0], o[1], o[2], if instance.spins { SPIN_SPEED } else { 0.0 }];
                    vertices.extend(instance.parts[p].iter().map(|v| GpuVertex { pivot, ..gpu_vertex(v, false) }));
                    let start = all_indices.len() as u32;
                    all_indices.extend(part.indices.iter().map(|i| base + i));
                    parts.push((start..all_indices.len() as u32, Cull::Instance(first_instance + n as u32)));
                    instance_parts[first_instance as usize + n].push(base);
                }
                // Models stay two-sided: their formats' windings are not
                // all checked yet.
                batches.push(DrawBatch { pass, material, lightmap: white_lightmap, parts, runs: Vec::new(), first_indirect: 0, view_model: false, one_sided: false });
            }
            first_instance += model.instances.len() as u32;
        }
        times.part("model textures and vertices");
        // World vertices are built face by face and a brush model's faces
        // are consecutive, so each model owns one range of vertices.
        let movers = mover_models
            .iter()
            .map(|&model| {
                let faces = map.bsp.models.get(model).map_or(0..0, |m| {
                    let first = m.first_face.max(0) as usize;
                    first..first + m.face_count.max(0) as usize
                });
                let used = faces
                    .filter_map(|f| map.world.face_ranges.get(f))
                    .flat_map(|r| &map.world.indices[r.start as usize..r.end as usize]);
                let (lo, hi) = used.fold((u32::MAX, 0), |(lo, hi), &i| (lo.min(i), hi.max(i + 1)));
                if lo >= hi {
                    return (0, Vec::new());
                }
                (lo, vertices[lo as usize..hi as usize].to_vec())
            })
            .collect();
        // With room for more copies ([`Renderer::add_copies`]): moving the
        // buffers to longer ones in a game froze it for half a second.
        let with_room = |label: &str, contents: &[u8], room: u64, usage: wgpu::BufferUsages| {
            let size = (contents.len() as u64 + room).min(device.limits().max_buffer_size).max(contents.len() as u64);
            let buffer = device.create_buffer(&wgpu::BufferDescriptor { label: Some(label), size, usage: usage | wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::COPY_SRC, mapped_at_creation: false });
            write_pieces(&queue, &buffer, contents);
            buffer
        };
        let vertices_used = std::mem::size_of_val(&vertices[..]) as u64;
        let vertex_buffer = with_room("vertices", bytemuck::cast_slice(&vertices), SPARE_VERTICES, wgpu::BufferUsages::VERTEX);
        // Uploaded once. Culling only chooses which ranges to draw, so
        // nothing is sent to the GPU when the view changes.
        let indices_used = std::mem::size_of_val(&all_indices[..]) as u64;
        let index_buffer = with_room("indices", bytemuck::cast_slice(&all_indices), SPARE_INDICES, wgpu::BufferUsages::INDEX);
        times.part("buffers");
        // Opaque surfaces first, then each kind of transparency.
        batches.sort_by_key(|b| b.pass);

        // Compiled once for this format, multisampling and detail.
        let made_for = (samples, config.format, [quality.gloss, quality.relief, quality.water]);
        let compile = || {
        let source = format!("{}{GRADE_WGSL}", include_str!("world.wgsl"));
        let module = device.create_shader_module(wgpu::ShaderModuleDescriptor { label: Some("world"), source: wgpu::ShaderSource::Wgsl(source.into()) });
        let layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("world"),
            bind_group_layouts: &[Some(&camera_layout), Some(&material_layout), Some(&texture_layout)],
            immediate_size: 0,
        });
        let plain_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor { label: Some("background"), bind_group_layouts: &[], immediate_size: 0 });
        let detailed_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("world, relief and gloss"),
            bind_group_layouts: &[Some(&camera_layout), Some(&material_layout), Some(&texture_layout), Some(&detail_layout)],
            immediate_size: 0,
        });
        let vertex_attributes = wgpu::vertex_attr_array![0 => Float32x3, 1 => Float32x2, 2 => Float32x2, 3 => Unorm8x4, 4 => Float32x4, 5 => Float32x3];
        let buffers = [Some(wgpu::VertexBufferLayout {
            array_stride: std::mem::size_of::<GpuVertex>() as u64,
            step_mode: wgpu::VertexStepMode::Vertex,
            attributes: &vertex_attributes,
        })];
        let detail_constants = [("GLOSS", f64::from(u8::from(quality.gloss))), ("RELIEF", f64::from(u8::from(quality.relief)))];
        let pipeline_culled = |entry: &str,
                               blend: Option<wgpu::BlendState>,
                               depth_write: bool,
                               compare: wgpu::CompareFunction,
                               bias: wgpu::DepthBiasState,
                               one_sided: bool| {
            device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                label: Some(entry),
                layout: Some(match entry {
                    "fs_background" => &plain_layout,
                    _ if entry.ends_with("_detail") => &detailed_layout,
                    _ => &layout,
                }),
                vertex: wgpu::VertexState {
                    module: &module,
                    entry_point: Some(match entry {
                        "fs_sky" => "vs_sky",
                        "fs_background" => "vs_background",
                        _ => "vs_main",
                    }),
                    compilation_options: Default::default(),
                    // The background's triangle has no vertices stored.
                    buffers: if entry == "fs_background" { &[] } else { &buffers },
                },
                // One-sided surfaces lose their back faces; the map's
                // triangles are clockwise seen from the front.
                primitive: wgpu::PrimitiveState {
                    front_face: wgpu::FrontFace::Cw,
                    cull_mode: one_sided.then_some(wgpu::Face::Back),
                    ..Default::default()
                },
                depth_stencil: Some(wgpu::DepthStencilState {
                    format: DEPTH_FORMAT,
                    depth_write_enabled: Some(depth_write),
                    depth_compare: Some(compare),
                    stencil: Default::default(),
                    bias,
                }),
                multisample: wgpu::MultisampleState { count: samples, ..Default::default() },
                fragment: Some(wgpu::FragmentState {
                    module: &module,
                    entry_point: Some(entry),
                    compilation_options: wgpu::PipelineCompilationOptions { constants: if entry.ends_with("_detail") { &detail_constants } else { &[] }, ..Default::default() },
                    targets: &[Some(wgpu::ColorTargetState {
                        format: config.format,
                        blend,
                        write_mask: if entry == "fs_depth" { wgpu::ColorWrites::empty() } else { wgpu::ColorWrites::ALL },
                    })],
                }),
                multiview_mask: None,
                cache: None,
            })
        };
        // Each pass twice: two-sided, then one-sided.
        let one_sided = std::cell::Cell::new(false);
        let pipeline_biased = |entry: &str, blend, depth_write, compare, bias| pipeline_culled(entry, blend, depth_write, compare, bias, one_sided.get());
        let pipeline = |entry: &str, blend: Option<wgpu::BlendState>, depth_write: bool, compare: wgpu::CompareFunction| {
            pipeline_biased(entry, blend, depth_write, compare, Default::default())
        };
        let component = |src, dst| wgpu::BlendComponent { src_factor: src, dst_factor: dst, operation: wgpu::BlendOperation::Add };
        use wgpu::BlendFactor as F;
        let additive = wgpu::BlendState { color: component(F::One, F::One), alpha: component(F::One, F::One) };
        let filter = wgpu::BlendState { color: component(F::Dst, F::Zero), alpha: component(F::Zero, F::One) };
        use wgpu::CompareFunction::LessEqual;
        let passes = || vec![
            (Pass::Depth, pipeline("fs_depth", None, true, LessEqual)),
            (Pass::Opaque, pipeline("fs_opaque", None, true, LessEqual)),
            (Pass::AlphaTest, pipeline("fs_alpha_test", None, true, LessEqual)),
            (Pass::Blend, pipeline("fs_blend", Some(wgpu::BlendState::ALPHA_BLENDING), false, LessEqual)),
            (Pass::Additive, pipeline("fs_blend", Some(additive), false, LessEqual)),
            (Pass::Aura, pipeline("fs_aura", Some(additive), false, LessEqual)),
            (Pass::Filter, pipeline("fs_filter", Some(filter), false, LessEqual)),
            (Pass::Camera, pipeline("fs_camera", None, true, LessEqual)),
            // `r_polygonoffset_decals_*`: pulled towards the camera so that
            // a decal flat on a wall wins the depth test.
            (
                Pass::Decal,
                pipeline_biased(
                    "fs_decal",
                    Some(wgpu::BlendState { color: component(F::Zero, F::OneMinusSrc), alpha: component(F::Zero, F::One) }),
                    false,
                    LessEqual,
                    wgpu::DepthBiasState { constant: -2, slope_scale: -2.0, clamp: 0.0 },
                ),
            ),
        ];
        let passes = || {
            let mut passes = passes();
            if quality.water {
                passes.push((Pass::OpaqueMirror, pipeline("fs_mirror_opaque_detail", None, true, LessEqual)));
                passes.push((Pass::Mirror, pipeline("fs_mirror_detail", Some(wgpu::BlendState::PREMULTIPLIED_ALPHA_BLENDING), false, LessEqual)));
            }
            if quality.detailed() {
                passes.push((Pass::OpaqueDetail, pipeline("fs_opaque_detail", None, true, LessEqual)));
                passes.push((Pass::AlphaTestDetail, pipeline("fs_alpha_test_detail", None, true, LessEqual)));
            }
            passes
        };
        let mut pipelines: Vec<(Pass, bool, wgpu::RenderPipeline)> = passes().into_iter().map(|(p, r)| (p, false, r)).collect();
        one_sided.set(true);
        pipelines.extend(passes().into_iter().map(|(p, r)| (p, true, r)));
        // The sky is seen from inside: two-sided.
        one_sided.set(false);
        let sky = pipeline("fs_sky", None, false, LessEqual);
        let background = pipeline("fs_background", None, false, LessEqual);
        Pipelines { made_for, world: pipelines, sky, background }
        };
        times.part("batches");
        let compiled = gpu.pipelines.borrow_mut().take().filter(|p| p.made_for == made_for).unwrap_or_else(compile);
        times.part("pipelines");
        *gpu.pipelines.borrow_mut() = Some(compiled.clone());
        let Pipelines { world: pipelines, sky: sky_pipeline, background, .. } = compiled;

        // The sky box surrounds the camera, behind everything: at the
        // farthest depth, with a view matrix that has no translation.
        let sky = map.sky_box.as_ref().filter(|_| quality.sky).map(|images| {
            let mut sky_vertices = Vec::with_capacity(24);
            let mut sky_indices: Vec<u32> = Vec::with_capacity(36);
            for axes in SKY_AXES {
                let base = sky_vertices.len() as u32;
                for (s, t) in [(-1.0f32, -1.0f32), (1.0, -1.0), (1.0, 1.0), (-1.0, 1.0)] {
                    let input = [s, t, 1.0];
                    let position = axes.map(|j| {
                        let v = input[(j.unsigned_abs() - 1) as usize];
                        if j > 0 { v * 100.0 } else { -v * 100.0 }
                    });
                    sky_vertices.push(GpuVertex {
                        position,
                        texcoord: [(s + 1.0) / 2.0, 1.0 - (t + 1.0) / 2.0],
                        lightmap_coord: [0.0; 2],
                        color: [255; 4],
                        pivot: [0.0; 4],
                        normal: [0.0; 3],
                    });
                }
                sky_indices.extend([base, base + 1, base + 2, base, base + 2, base + 3]);
            }
            let camera_buffer = device.create_buffer(&wgpu::BufferDescriptor {
                label: Some("sky camera"),
                size: std::mem::size_of::<CameraUniform>() as u64,
                usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
                mapped_at_creation: false,
            });
            let camera_view_buffer = device.create_buffer(&wgpu::BufferDescriptor {
                label: Some("sky camera view"),
                size: std::mem::size_of::<CameraUniform>() as u64,
                usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
                mapped_at_creation: false,
            });
            Sky {
                camera_view_group: device.create_bind_group(&wgpu::BindGroupDescriptor {
                    label: Some("sky camera view"),
                    layout: &camera_layout,
                    entries: &[wgpu::BindGroupEntry { binding: 0, resource: camera_view_buffer.as_entire_binding() }],
                }),
                camera_view_buffer,
                pipeline: sky_pipeline.clone(),
                camera_group: device.create_bind_group(&wgpu::BindGroupDescriptor {
                    label: Some("sky camera"),
                    layout: &camera_layout,
                    entries: &[wgpu::BindGroupEntry { binding: 0, resource: camera_buffer.as_entire_binding() }],
                }),
                camera_buffer,
                vertex_buffer: device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
                    label: Some("sky vertices"),
                    contents: bytemuck::cast_slice(&sky_vertices),
                    usage: wgpu::BufferUsages::VERTEX,
                }),
                index_buffer: device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
                    label: Some("sky indices"),
                    contents: bytemuck::cast_slice(&sky_indices),
                    usage: wgpu::BufferUsages::INDEX,
                }),
                sides: images
                    .iter()
                    .map(|image| material_group(&upload_reduced(image, false, quality.picmip), None, &clamp, identity[0].as_entire_binding()))
                    .collect(),
            }
        });

        // Every part could be its own run, which bounds the buffer size.
        let max_runs: usize = batches.iter().map(|b| b.parts.len()).sum();
        let indirect = gpu.indirect_execution.then(|| {
                device.create_buffer(&wgpu::BufferDescriptor {
                    label: Some("indirect draws"),
                    size: (max_runs.max(1) * std::mem::size_of::<wgpu::util::DrawIndexedIndirectArgs>()) as u64,
                    usage: wgpu::BufferUsages::INDIRECT | wgpu::BufferUsages::COPY_DST,
                    mapped_at_creation: false,
                })
            });
        let overlay = crate::overlay::Overlay::new(&device, config.format);
        let upscale = crate::upscale::Upscale::new(&device, config.format, DEPTH_FORMAT, samples);
        let bloom = crate::bloom::Bloom::new(&device, config.format);
        times.part("rest");
        times.print("renderer's steps");
        let painter = {
            let (device, queue) = (device.clone(), queue.clone());
            Painter::new(move |image: &Image, picmip| upload_texture(&device, &queue, image, true, picmip))
        };
        Ok(move |gpu: Gpu| {
            let mut renderer = Self {
                model_materials,
                material_layout,
                dark,
                detail_layout,
                repeat,
                transforms_data: vec![0; transforms.size() as usize],
                transforms,
                identity,
                picmip: quality.picmip,
                textures,
                painter,
                overlay,
                upscale,
                bloom,
                gpu_times: crate::gputimes::GpuTimes::new(&device, &queue),
                gpu,
                device,
                queue,
                depth,
                samples,
                msaa: None,
                camera_buffer,
                camera_group,
                camera_view_buffer,
                camera_view_group,
                camera_view: None,
                camera_target: None,
                clamp,
                pipelines,
                vertex_buffer,
                vertices_used,
                indices_used,
                movers,
                instance_parts,
                index_buffer,
                materials,
                lightmaps,
                batches,
                sky,
                background,
                white_lightmap,
                indirect,
                visible_triangles: 0,
                acquire_wait: std::time::Duration::ZERO,
                draw_parts: Vec::new(),
            };
            renderer.set_visible(None, None);
            renderer
        })
    }

    /// Choose the index ranges to draw from the visible BSP faces and model
    /// copies; `None` shows all of them. Parts of a batch are stored next to
    /// each other, so consecutive visible parts become one draw call.
    pub fn set_visible(&mut self, faces: Option<&[bool]>, instances: Option<&[bool]>) {
        let shown = |set: Option<&[bool]>, i: u32| set.is_none_or(|v| v.get(i as usize).copied().unwrap_or(true));
        let mut indices = 0usize;
        for batch in &mut self.batches {
            batch.runs.clear();
            for (range, cull) in &batch.parts {
                let shown = match *cull {
                    Cull::Face(f) => shown(faces, f),
                    Cull::Instance(i) => shown(instances, i),
                };
                if !shown || range.is_empty() {
                    continue;
                }
                indices += range.len();
                match batch.runs.last_mut() {
                    Some(run) if run.end == range.start => run.end = range.end,
                    _ => batch.runs.push(range.clone()),
                }
            }
        }
        self.visible_triangles = indices / 3;

        if let Some(buffer) = &self.indirect {
            let mut args: Vec<u8> = Vec::new();
            let mut next = 0u32;
            for batch in &mut self.batches {
                batch.first_indirect = next;
                for run in &batch.runs {
                    let draw = wgpu::util::DrawIndexedIndirectArgs {
                        index_count: run.end - run.start,
                        instance_count: 1,
                        first_index: run.start,
                        base_vertex: 0,
                        first_instance: 0,
                    };
                    args.extend_from_slice(draw.as_bytes());
                    next += 1;
                }
            }
            if !args.is_empty() {
                self.queue.write_buffer(buffer, 0, &args);
            }
        }
    }

    /// Draw calls issued for the world and models in the last visible set.
    pub fn draw_calls(&self) -> usize {
        self.batches.iter().map(|b| b.runs.len()).sum()
    }

    fn create_depth(device: &wgpu::Device, config: &wgpu::SurfaceConfiguration, samples: u32) -> wgpu::TextureView {
        device
            .create_texture(&wgpu::TextureDescriptor {
                label: Some("depth"),
                size: wgpu::Extent3d { width: config.width, height: config.height, depth_or_array_layers: 1 },
                mip_level_count: 1,
                sample_count: samples,
                dimension: wgpu::TextureDimension::D2,
                format: DEPTH_FORMAT,
                usage: wgpu::TextureUsages::RENDER_ATTACHMENT,
                view_formats: &[],
            })
            .create_view(&Default::default())
    }

    /// Place moving brush model `index` (in `mover_models` order) at
    /// `origin + rotation * stored position`.
    /// Replace the vertices of model copy `instance` (in instance order)
    /// with placed vertices of the same layout, such as a new pose.
    pub fn update_instance(&mut self, instance: usize, parts: &[Vec<Vertex>]) {
        self.vertex_sender().send(instance, parts);
    }

    /// What sends copies' vertices ([`Renderer::update_instance`]), from
    /// any thread.
    pub fn vertex_sender(&self) -> VertexSender<'_> {
        VertexSender { queue: &self.queue, vertex_buffer: &self.vertex_buffer, instance_parts: &self.instance_parts }
    }

    /// The GPU drawn with.
    pub fn gpu(&self) -> &Gpu {
        &self.gpu
    }

    /// Draw part `part` of model `model` (in the order given to
    /// [`Renderer::new`]) with `paint` from now on, in all its copies, as
    /// for another skin or other colours: at once when its texture is
    /// there, else once painted ([`Renderer::wear_painted`]), as before
    /// until then. Its shader stays; an animated texture becomes this one
    /// image. A part not drawn is left alone.
    pub fn paint_part(&mut self, model: usize, part: usize, paint: &Paint) {
        let Some(&Some(m)) = self.model_materials.get(model).and_then(|p| p.get(part)) else { return };
        let picmip = if self.materials[m].full_size { 0 } else { self.picmip };
        let glow = paint.glow.as_ref().map(|image| cached_texture(&mut self.textures.borrow_mut(), &self.device, &self.queue, image, true, picmip));
        self.materials[m].glow = glow;
        // The model's own image, sent already.
        let known = (std::sync::Arc::as_ptr(&paint.base.rgba) as usize, true, picmip);
        if paint.colors.is_none() && self.textures.borrow().get(&known).is_some_and(|(pixels, _)| pixels.strong_count() > 0) {
            self.painter.forget(m);
            let group = self.material_group(&paint.base, self.materials[m].glow.as_ref(), picmip, self.materials[m].transform);
            self.materials[m].frames = vec![group];
        } else if let Some(view) = self.painter.ask(m, paint, picmip).map(|p| p.texture.clone()) {
            self.materials[m].frames = vec![self.view_group(&view, self.materials[m].glow.as_ref(), self.materials[m].transform)];
        }
    }

    /// Show the textures painted since the last call ([`Renderer::paint_part`]).
    pub fn wear_painted(&mut self) {
        let mut ready = Vec::new();
        self.painter.ready(|material, painted| ready.push((material, painted.texture.clone())));
        for (m, view) in ready {
            self.materials[m].frames = vec![self.view_group(&view, self.materials[m].glow.as_ref(), self.materials[m].transform)];
        }
    }

    /// What a material binds to draw with `image`, shrunk by `picmip`.
    fn material_group(&self, image: &Image, glow: Option<&wgpu::TextureView>, picmip: u32, transform: Option<u64>) -> wgpu::BindGroup {
        let view = cached_texture(&mut self.textures.borrow_mut(), &self.device, &self.queue, image, true, picmip);
        self.view_group(&view, glow, transform)
    }

    /// What a material binds to draw with the texture `view`, giving off `glow`.
    fn view_group(&self, view: &wgpu::TextureView, glow: Option<&wgpu::TextureView>, transform: Option<u64>) -> wgpu::BindGroup {
        let transform = transform_binding(&self.transforms, &self.identity, transform, glow.is_some());
        self.device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: None,
            layout: &self.material_layout,
            entries: &[
                wgpu::BindGroupEntry { binding: 0, resource: wgpu::BindingResource::TextureView(view) },
                wgpu::BindGroupEntry { binding: 1, resource: wgpu::BindingResource::Sampler(&self.repeat) },
                wgpu::BindGroupEntry { binding: 2, resource: transform },
                wgpu::BindGroupEntry { binding: 3, resource: wgpu::BindingResource::TextureView(glow.unwrap_or(&self.dark)) },
            ],
        })
    }

    /// Draw `models` too, after every copy there: more copies of the models
    /// `sources` (one for each, numbered as in [`Renderer::new`]), in their
    /// own images. Only the new copies are sent: building the renderer
    /// again took 0.3 s, and 2.3 s on a map of 485,000 triangles. `false`,
    /// with nothing changed, when the GPU's buffers cannot be that large.
    pub fn add_copies(&mut self, models: &[PlacedModel], sources: &[usize]) -> bool {
        let vertex_size = std::mem::size_of::<GpuVertex>() as u64;
        let (old_vertices, old_indices) = (self.vertices_used, self.indices_used);
        let (mut vertices, mut indices): (Vec<GpuVertex>, Vec<u32>) = (Vec::new(), Vec::new());
        let (mut materials, mut batches) = (Vec::new(), Vec::new());
        let (mut model_materials, mut instance_parts) = (Vec::new(), Vec::new());
        for (model, &source) in models.iter().zip(sources) {
            let first_instance = (self.instance_parts.len() + instance_parts.len()) as u32;
            let mut placed: Vec<Vec<u32>> = vec![Vec::new(); model.instances.len()];
            let mut own = vec![None; model.parts.len()];
            for (p, part) in model.parts.iter().enumerate() {
                let Some(like) = self.model_materials.get(source).and_then(|m| m.get(p).copied().flatten()) else { continue };
                let Some(pass) = self.batches.iter().find(|b| b.material == like).map(|b| b.pass) else { continue };
                let like = &self.materials[like];
                let picmip = if like.full_size { 0 } else { self.picmip };
                let frames = material_images(&part.material).iter().map(|image| self.material_group(image, like.glow.as_ref(), picmip, like.transform)).collect();
                let material = self.materials.len() + materials.len();
                materials.push(GpuMaterial { frames, frequency: like.frequency, tc_mods: like.tc_mods.clone(), transform: like.transform, full_size: like.full_size, glow: like.glow.clone(), detail: like.detail.clone(), reflection: like.reflection.clone() });
                own[p] = Some(material);
                let mut parts = Vec::with_capacity(model.instances.len());
                for (n, instance) in model.instances.iter().enumerate() {
                    let base = (old_vertices / vertex_size) as u32 + vertices.len() as u32;
                    vertices.extend(instance.parts[p].iter().map(GpuVertex::still));
                    let start = (old_indices / 4) as u32 + indices.len() as u32;
                    indices.extend(part.indices.iter().map(|i| base + i));
                    parts.push((start..start + part.indices.len() as u32, Cull::Instance(first_instance + n as u32)));
                    placed[n].push(base);
                }
                batches.push(DrawBatch { pass, material, lightmap: self.white_lightmap, parts, runs: Vec::new(), first_indirect: 0, view_model: false, one_sided: false });
            }
            model_materials.push(own);
            instance_parts.append(&mut placed);
        }
        let limit = self.device.limits().max_buffer_size;
        let (new_vertices, new_indices) = (vertices.len() as u64 * vertex_size, indices.len() as u64 * 4);
        if old_vertices + new_vertices > limit || old_indices + new_indices > limit {
            return false;
        }
        // In the room kept, else in longer buffers.
        let append = |buffer: &mut wgpu::Buffer, used: &mut u64, added: &[u8], room: u64| {
            let end = *used + added.len() as u64;
            if end > buffer.size() {
                let new = self.device.create_buffer(&wgpu::BufferDescriptor { label: Some("longer"), size: (end + room).min(limit), usage: buffer.usage(), mapped_at_creation: false });
                let mut encoder = self.device.create_command_encoder(&Default::default());
                encoder.copy_buffer_to_buffer(buffer, 0, &new, 0, *used);
                self.queue.submit([encoder.finish()]);
                *buffer = new;
            }
            if !added.is_empty() {
                self.queue.write_buffer(buffer, *used, added);
            }
            *used = end;
        };
        append(&mut self.vertex_buffer, &mut self.vertices_used, bytemuck::cast_slice(&vertices), SPARE_VERTICES);
        append(&mut self.index_buffer, &mut self.indices_used, bytemuck::cast_slice(&indices), SPARE_INDICES);
        self.materials.extend(materials);
        self.model_materials.extend(model_materials);
        self.instance_parts.extend(instance_parts);
        self.batches.extend(batches);
        self.batches.sort_by_key(|b| b.pass);
        // Written whole at the next visible set.
        if let Some(indirect) = &mut self.indirect {
            let runs: usize = self.batches.iter().map(|b| b.parts.len()).sum();
            let size = (runs.max(1) * std::mem::size_of::<wgpu::util::DrawIndexedIndirectArgs>()) as u64;
            *indirect = self.device.create_buffer(&wgpu::BufferDescriptor { label: Some("indirect draws"), size, usage: indirect.usage(), mapped_at_creation: false });
        }
        for batch in &mut self.batches {
            batch.runs.clear();
        }
        true
    }

    pub fn move_model(&mut self, index: usize, origin: glam::Vec3, rotation: glam::Mat3) {
        let Some((first, base)) = self.movers.get(index) else { return };
        if base.is_empty() {
            return;
        }
        let moved: Vec<GpuVertex> = base
            .iter()
            .map(|v| GpuVertex {
                position: (origin + rotation * glam::Vec3::from(v.position)).into(),
                normal: (rotation * glam::Vec3::from(v.normal)).into(),
                ..*v
            })
            .collect();
        let offset = u64::from(*first) * std::mem::size_of::<GpuVertex>() as u64;
        self.queue.write_buffer(&self.vertex_buffer, offset, bytemuck::cast_slice(&moved));
    }

    pub fn resize(&mut self, width: u32, height: u32) {
        if width == 0 || height == 0 {
            return;
        }
        self.gpu.resize(width, height);
        self.depth = Self::create_depth(&self.device, &self.gpu.config, self.samples);
    }

    /// The drawing's height in pixels.
    pub fn pixel_height(&self) -> u32 {
        self.gpu.config.height.max(1)
    }

    pub fn aspect(&self) -> f32 {
        self.gpu.config.width as f32 / self.gpu.config.height.max(1) as f32
    }

    pub fn draw_count(&self) -> usize {
        self.batches.len()
    }

    /// Draw a frame. `sky_view_proj` is the same camera without translation.
    /// `time` is in seconds and drives shader and model animation.
    /// `lights` beyond [`MAX_LIGHTS`] are left out.
    /// Draw the model copies `instances` as the first-person weapon, in
    /// front of the world.
    pub fn mark_view_model(&mut self, instances: &[usize]) {
        for batch in &mut self.batches {
            batch.view_model = batch.parts.iter().any(|(_, cull)| matches!(cull, Cull::Instance(i) if instances.contains(&(*i as usize))));
        }
    }

    /// Upload the HUD's pictures, decoded, by name.
    pub fn load_pictures(&mut self, images: &[(String, Image)]) {
        self.overlay.load(&self.device, &self.queue, images);
    }

    /// Draw the world, then `pics` over it on a console `console_width`
    /// units wide.
    /// The `func_camera` view to show on `dp_camera` surfaces this frame:
    /// or the reflection to lay on mirrors; `None` hides the former and
    /// draws the latter plain.
    pub fn set_camera_view(&mut self, view: Option<SecondView>) {
        self.camera_view = view;
    }

    /// A [`CameraTarget`] of `size`, sampled as the world's frame is.
    fn camera_target(&self, size: (u32, u32)) -> CameraTarget {
        let texture = |label, format, samples, usage| {
            self.device
                .create_texture(&wgpu::TextureDescriptor {
                    label: Some(label),
                    size: wgpu::Extent3d { width: size.0, height: size.1, depth_or_array_layers: 1 },
                    mip_level_count: 1,
                    sample_count: samples,
                    dimension: wgpu::TextureDimension::D2,
                    format,
                    usage,
                    view_formats: &[],
                })
                .create_view(&Default::default())
        };
        let format = self.gpu.config.format;
        let color = texture("camera view", format, 1, wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::TEXTURE_BINDING);
        let msaa = (self.samples > 1).then(|| texture("camera view, multisampled", format, self.samples, wgpu::TextureUsages::RENDER_ATTACHMENT));
        let depth = texture("camera view depth", DEPTH_FORMAT, self.samples, wgpu::TextureUsages::RENDER_ATTACHMENT);
        let group = self.device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("camera view"),
            layout: &self.material_layout,
            entries: &[
                wgpu::BindGroupEntry { binding: 0, resource: wgpu::BindingResource::TextureView(&color) },
                wgpu::BindGroupEntry { binding: 1, resource: wgpu::BindingResource::Sampler(&self.clamp) },
                wgpu::BindGroupEntry { binding: 2, resource: self.identity[0].as_entire_binding() },
                wgpu::BindGroupEntry { binding: 3, resource: wgpu::BindingResource::TextureView(&self.dark) },
            ],
        });
        CameraTarget { size, msaa, color, depth, group }
    }

    /// The sky, where nothing opaque hides it.
    /// What is seen where no surface is: the sky box, else black. Every
    /// pixel of the view is so written once at least, and the view needs no
    /// clearing first ([`Renderer::first_colour`]).
    fn draw_background(&self, pass: &mut wgpu::RenderPass<'_>, camera_view: bool) {
        match &self.sky {
            Some(sky) => self.draw_sky(sky, pass, camera_view),
            None => {
                pass.set_pipeline(&self.background);
                pass.draw(0..3, 0..1);
            }
        }
    }

    /// How the world's picture starts. [`Renderer::draw_background`] writes
    /// what the surfaces leave, so it is not cleared: filling the screen
    /// once more took a tenth of a frame (Intel UHD 630, 2560x1440). Phones'
    /// GPUs clear for nothing, and would read the old picture otherwise.
    fn first_colour() -> wgpu::LoadOp<wgpu::Color> {
        if cfg!(target_os = "android") {
            return wgpu::LoadOp::Clear(SKY_COLOR);
        }
        // SAFETY: draw_scene always draws the background, over the whole
        // view, behind what it drew: no pixel keeps what it held.
        wgpu::LoadOp::DontCare(unsafe { wgpu::LoadOpDontCare::enabled() })
    }

    fn draw_sky(&self, sky: &Sky, pass: &mut wgpu::RenderPass<'_>, camera_view: bool) {
        pass.set_pipeline(&sky.pipeline);
        pass.set_bind_group(0, if camera_view { &sky.camera_view_group } else { &sky.camera_group }, &[]);
        pass.set_bind_group(2, &self.lightmaps[self.white_lightmap], &[]);
        pass.set_vertex_buffer(0, sky.vertex_buffer.slice(..));
        pass.set_index_buffer(sky.index_buffer.slice(..), wgpu::IndexFormat::Uint32);
        for (side, group) in sky.sides.iter().enumerate() {
            pass.set_bind_group(1, group, &[]);
            let first = side as u32 * 6;
            pass.draw_indexed(first..first + 6, 0, 0..1);
        }
    }

    /// The visible opaque batches, the sky, then the others, into `pass`
    /// of `size` pixels. The sky first painted the whole screen, mostly
    /// for nothing: a fifth of the frame on an Intel UHD 630.
    /// For a camera view (`camera_view`): its camera, without the
    /// first-person weapon nor the camera surfaces themselves.
    fn draw_scene(&self, pass: &mut wgpu::RenderPass<'_>, camera_view: bool, time: f32, (width, height): (f32, f32)) {
        let bind = |pass: &mut wgpu::RenderPass<'_>| {
            pass.set_bind_group(0, if camera_view { &self.camera_view_group } else { &self.camera_group }, &[]);
            pass.set_vertex_buffer(0, self.vertex_buffer.slice(..));
            pass.set_index_buffer(self.index_buffer.slice(..), wgpu::IndexFormat::Uint32);
        };
        bind(pass);
        let mut background = true;
        let mut current = None;
        let mut front = false;
        let camera_group = self.camera_target.as_ref().map(|t| &t.group);
        // The opaque surfaces' depth first, so that each pixel's colour is
        // written once whatever lies behind: what a frame costs is mostly
        // those writes (a tenth to a quarter more frames a second on an
        // Intel UHD 630). Phones' GPUs sort that out by themselves.
        let first = (!cfg!(target_os = "android")).then(|| self.batches.iter().filter(|b| b.pass == Pass::Opaque).map(|b| (Pass::Depth, b)));
        for (step, batch) in first.into_iter().flatten().chain(self.batches.iter().map(|b| (b.pass, b))).filter(|(_, b)| !b.runs.is_empty()) {
            if batch.pass == Pass::Camera && (camera_view || camera_group.is_none() || self.camera_view.is_none_or(|v| v.mirror.is_some())) {
                continue;
            }
            if camera_view && batch.view_model {
                continue;
            }
            // Batches are sorted by pass: the first one seen through.
            if step > Pass::AlphaTest && std::mem::take(&mut background) {
                pass.set_viewport(0.0, 0.0, width, height, 0.0, 1.0);
                front = false;
                self.draw_background(pass, camera_view);
                bind(pass);
                current = None;
            }
            // In the mirror itself, surfaces that reflect are left out: the
            // one reflected in would hide the rest.
            let material = &self.materials[batch.material];
            let mirror = self.camera_view.is_some_and(|v| v.mirror.is_some());
            if camera_view && mirror && material.reflection.is_some() {
                continue;
            }
            let reflection = material.reflection.as_ref().filter(|_| mirror).and_then(|r| r.group.as_ref());
            let detail = material.detail.as_ref().filter(|_| reflection.is_none());
            let step = match (step, detail) {
                (Pass::Opaque | Pass::AlphaTest, _) if reflection.is_some() => Pass::OpaqueMirror,
                (Pass::Blend | Pass::Additive, _) if reflection.is_some() => Pass::Mirror,
                (Pass::Opaque, Some(_)) => Pass::OpaqueDetail,
                (Pass::AlphaTest, Some(_)) => Pass::AlphaTestDetail,
                _ => step,
            };
            if batch.view_model != front {
                front = batch.view_model;
                pass.set_viewport(0.0, 0.0, width, height, 0.0, if front { 0.0625 } else { 1.0 });
            }
            // A mirror turns the triangles round: back faces are not told.
            let one_sided = batch.one_sided && !(camera_view && mirror);
            if current != Some((step, one_sided)) {
                let pipeline = &self.pipelines.iter().find(|(p, o, _)| *p == step && *o == one_sided).unwrap().2;
                pass.set_pipeline(pipeline);
                current = Some((step, one_sided));
            }
            let group = match (batch.pass, camera_group) {
                (Pass::Camera, Some(g)) => g,
                _ => self.materials[batch.material].frame(time),
            };
            pass.set_bind_group(1, group, &[]);
            pass.set_bind_group(2, &self.lightmaps[batch.lightmap], &[]);
            if let Some(detail) = reflection.or(detail).filter(|_| step != Pass::Depth) {
                pass.set_bind_group(3, detail, &[]);
            }
            match &self.indirect {
                Some(buffer) => {
                    let stride = std::mem::size_of::<wgpu::util::DrawIndexedIndirectArgs>() as u64;
                    pass.multi_draw_indexed_indirect(buffer, u64::from(batch.first_indirect) * stride, batch.runs.len() as u32);
                }
                None => {
                    for run in &batch.runs {
                        pass.draw_indexed(run.clone(), 0, 0..1);
                    }
                }
            }
        }
        if background {
            pass.set_viewport(0.0, 0.0, width, height, 0.0, 1.0);
            self.draw_background(pass, camera_view);
        }
    }

    #[allow(clippy::too_many_arguments)]
    pub fn render(
        &mut self,
        view_proj: glam::Mat4,
        sky_view_proj: glam::Mat4,
        time: f32,
        settings: &Settings,
        lights: &[DynamicLight],
        pics: &[crate::hud::Pic],
        console_width: f32,
        overlay: Overlay,
    ) {
        let size = (self.gpu.config.width, self.gpu.config.height);
        let acquire = std::time::Instant::now();
        let frame = self.gpu.frame();
        self.acquire_wait = acquire.elapsed() + std::mem::take(&mut self.gpu.prepare_wait);
        self.draw_parts.clear();
        let mut mark = std::time::Instant::now();
        let mut part = |parts: &mut Vec<(&'static str, std::time::Duration)>, name: &'static str| {
            let now = std::time::Instant::now();
            parts.push((name, now - mark));
            mark = now;
        };
        let Some(frame) = frame else {
            // A lost surface was reconfigured: the depth buffer follows.
            if (self.gpu.config.width, self.gpu.config.height) != size {
                self.depth = Self::create_depth(&self.device, &self.gpu.config, self.samples);
            }
            return;
        };
        let mut packed = [[0.0; 8]; MAX_LIGHTS];
        let count = lights.len().min(MAX_LIGHTS);
        for (slot, l) in packed.iter_mut().zip(lights) {
            *slot = [l.origin.x, l.origin.y, l.origin.z, l.radius, l.color.x, l.color.y, l.color.z, 0.0];
        }
        let uniform = CameraUniform {
            view_proj: view_proj.to_cols_array_2d(),
            params: [settings.overbright, f32::from(u8::from(settings.lighting_only)), time, count as f32],
            ramp: settings.color.uniform()[0],
            extra: [settings.color.saturation, settings.ambient / 64.0, 0.0, 0.0],
            eye: [settings.eye.x, settings.eye.y, settings.eye.z, 0.0],
            mirror: self.camera_view.and_then(|v| v.mirror).map_or([0.0; 4], |m| m.to_array()),
            lights: packed,
        };
        let sky_uniform = |view_proj: glam::Mat4| CameraUniform {
            view_proj: view_proj.to_cols_array_2d(),
            params: [1.0, 0.0, 0.0, 0.0],
            ramp: settings.color.uniform()[0],
            extra: [settings.color.saturation, 0.0, 0.0, 0.0],
            eye: [0.0; 4],
            mirror: [0.0; 4],
            lights: [[0.0; 8]; MAX_LIGHTS],
        };
        // The texture matrices, written in one go when one moved.
        let mut moved = false;
        for material in &self.materials {
            if let Some(offset) = material.transform {
                let m = TexUniform::new(texture_matrix(&material.tc_mods, time), material.glow.is_some());
                let slot = &mut self.transforms_data[offset as usize..offset as usize + std::mem::size_of::<TexUniform>()];
                if slot != bytemuck::bytes_of(&m) {
                    slot.copy_from_slice(bytemuck::bytes_of(&m));
                    moved = true;
                }
            }
        }
        if moved {
            self.queue.write_buffer(&self.transforms, 0, &self.transforms_data);
        }
        part(&mut self.draw_parts, "draw: texture matrices");

        let view = frame.view.clone();
        // `r_viewscale` below 1: the world goes to a smaller texture,
        // stretched over the frame before the HUD.
        let full = (self.gpu.config.width, self.gpu.config.height);
        // FXAA reads the world from a texture, even at full size.
        let scaled = crate::upscale::scaled_size(full.0, full.1, settings.viewscale).or((settings.fxaa || settings.blur.is_some() || settings.bloom).then_some(full));
        let (world_view, world_depth, (width, height)) = match scaled {
            Some(size) => {
                let (color, depth) = self.upscale.target(&self.device, size);
                (color, depth, size)
            }
            None => {
                self.upscale.release();
                (view.clone(), self.depth.clone(), (self.gpu.config.width, self.gpu.config.height))
            }
        };
        // Multisampled: drawn into its own texture, resolved into the
        // world's view.
        let msaa = (self.samples > 1).then(|| {
            if self.msaa.as_ref().is_none_or(|(size, _)| *size != (width, height)) {
                let view = self
                    .device
                    .create_texture(&wgpu::TextureDescriptor {
                        label: Some("multisampled view"),
                        size: wgpu::Extent3d { width, height, depth_or_array_layers: 1 },
                        mip_level_count: 1,
                        sample_count: self.samples,
                        dimension: wgpu::TextureDimension::D2,
                        format: self.gpu.config.format,
                        usage: wgpu::TextureUsages::RENDER_ATTACHMENT,
                        view_formats: &[],
                    })
                    .create_view(&Default::default());
                self.msaa = Some(((width, height), view));
            }
            self.msaa.as_ref().expect("made above").1.clone()
        });
        self.queue.write_buffer(&self.camera_buffer, 0, bytemuck::bytes_of(&uniform));
        let mut encoder = self.device.create_command_encoder(&Default::default());
        if let Some(t) = &mut self.gpu_times {
            self.draw_parts.extend(t.begin(&mut encoder));
        }
        let time_gpu = |times: &mut Option<crate::gputimes::GpuTimes>, encoder: &mut wgpu::CommandEncoder, name| {
            if let Some(t) = times {
                t.mark(encoder, name);
            }
        };
        // A `dp_camera` surface in sight: its camera's view first.
        // Or a mirror's.
        let shown = |b: &DrawBatch, mirror: bool| !b.runs.is_empty() && if mirror { self.materials[b.material].reflection.is_some() } else { b.pass == Pass::Camera };
        self.camera_view = self.camera_view.filter(|v| self.batches.iter().any(|b| shown(b, v.mirror.is_some())));
        if let Some(SecondView { view_proj, sky_view_proj, eye, mirror }) = self.camera_view {
            // Square, as its 90° view: half the screen's height.
            let side = (width.min(height) / 2).max(1);
            let size = if mirror.is_some() { ((width / 2).max(1), (height / 2).max(1)) } else { (side, side) };
            if self.camera_target.as_ref().is_none_or(|t| t.size != size) {
                let target = self.camera_target(size);
                for r in self.materials.iter_mut().filter_map(|m| m.reflection.as_mut()) {
                    r.group = Some(self.device.create_bind_group(&wgpu::BindGroupDescriptor {
                        label: Some("reflection"),
                        layout: &self.detail_layout,
                        entries: &[
                            wgpu::BindGroupEntry { binding: 0, resource: wgpu::BindingResource::TextureView(&r.normal) },
                            wgpu::BindGroupEntry { binding: 1, resource: wgpu::BindingResource::TextureView(&target.color) },
                            wgpu::BindGroupEntry { binding: 2, resource: r.numbers.as_entire_binding() },
                        ],
                    }));
                }
                self.camera_target = Some(target);
            }
            let camera = CameraUniform { view_proj: view_proj.to_cols_array_2d(), eye: [eye.x, eye.y, eye.z, 0.0], mirror: [0.0; 4], ..uniform };
            self.queue.write_buffer(&self.camera_view_buffer, 0, bytemuck::bytes_of(&camera));
            if let Some(sky) = &self.sky {
                self.queue.write_buffer(&sky.camera_view_buffer, 0, bytemuck::bytes_of(&sky_uniform(sky_view_proj)));
            }
            let target = self.camera_target.as_ref().expect("made above");
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("camera view"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: target.msaa.as_ref().unwrap_or(&target.color),
                    depth_slice: None,
                    resolve_target: target.msaa.is_some().then_some(&target.color),
                    ops: wgpu::Operations {
                        load: Self::first_colour(),
                        store: if target.msaa.is_some() { wgpu::StoreOp::Discard } else { wgpu::StoreOp::Store },
                    },
                })],
                depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment {
                    view: &target.depth,
                    depth_ops: Some(wgpu::Operations { load: wgpu::LoadOp::Clear(1.0), store: wgpu::StoreOp::Discard }),
                    stencil_ops: None,
                }),
                ..Default::default()
            });
            self.draw_scene(&mut pass, true, time, (size.0 as f32, size.1 as f32));
        }
        {
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("world"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: msaa.as_ref().unwrap_or(&world_view),
                    depth_slice: None,
                    resolve_target: msaa.is_some().then_some(&world_view),
                    ops: wgpu::Operations {
                        load: Self::first_colour(),
                        store: if msaa.is_some() { wgpu::StoreOp::Discard } else { wgpu::StoreOp::Store },
                    },
                })],
                depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment {
                    view: &world_depth,
                    depth_ops: Some(wgpu::Operations { load: wgpu::LoadOp::Clear(1.0), store: wgpu::StoreOp::Discard }),
                    stencil_ops: None,
                }),
                ..Default::default()
            });
            if let Some(sky) = &self.sky {
                self.queue.write_buffer(&sky.camera_buffer, 0, bytemuck::bytes_of(&sky_uniform(sky_view_proj)));
            }
            self.draw_scene(&mut pass, false, time, (width as f32, height as f32));
        }
        part(&mut self.draw_parts, "draw: world");
        time_gpu(&mut self.gpu_times, &mut encoder, "GPU: world");
        if scaled.is_some() {
            self.upscale.blur(&self.device, &mut encoder, settings.blur);
            self.upscale.draw(&mut encoder, &view, settings.fxaa);
        }
        if settings.bloom {
            self.bloom.draw(&self.device, &self.queue, &mut encoder, &world_view, (width, height), &view);
        } else {
            self.bloom.release();
        }
        part(&mut self.draw_parts, "draw: effects");
        time_gpu(&mut self.gpu_times, &mut encoder, "GPU: effects");
        self.overlay.draw(&self.device, &mut encoder, &view, pics, console_width, &settings.color);
        part(&mut self.draw_parts, "draw: hud");
        time_gpu(&mut self.gpu_times, &mut encoder, "GPU: hud");
        overlay(&self.gpu, &mut encoder, &view);
        part(&mut self.draw_parts, "draw: menus and console");
        time_gpu(&mut self.gpu_times, &mut encoder, "GPU: menus and console");
        if let Some(t) = &self.gpu_times {
            t.end(&mut encoder);
        }
        self.gpu.present(encoder, frame);
        if let Some(t) = &mut self.gpu_times {
            t.sent();
        }
        part(&mut self.draw_parts, "draw: submit and present");
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use glam::Vec3;

    /// `BuildGammaTable16` for one value, in 0 to 1.
    fn darkplaces(t: f32, gamma: f32, contrast: f32, brightness: f32, boost: f32) -> f32 {
        let t = boost * t / ((boost - 1.0) * t + 1.0);
        (t.powf(1.0 / gamma) * contrast + brightness).clamp(0.0, 1.0)
    }

    #[test]
    fn frames_wait_for_the_screen_only_with_vsync() {
        use wgpu::PresentMode::{AutoNoVsync, AutoVsync, Fifo, Immediate, Mailbox};
        let all = [Fifo, Mailbox, Immediate];
        assert_eq!(present_mode(true, true, &all), AutoVsync);
        assert_eq!(present_mode(false, true, &all), Immediate);
        assert_eq!(present_mode(false, false, &all), Mailbox);
        assert_eq!(present_mode(false, true, &[Fifo, Mailbox]), Mailbox);
        assert_eq!(present_mode(false, true, &[Fifo]), AutoNoVsync);
    }

    /// Each texel is the mean of four, the last row or column repeated.
    #[test]
    fn textures_are_halved_by_their_mean() {
        for (width, height) in [(4u32, 4u32), (5, 3), (1, 4), (4, 1), (3, 3), (1, 1)] {
            let rgba: Vec<u8> = (0..width * height * 4).map(|i| (i * 37 % 251) as u8).collect();
            let image = Image { width, height, rgba: std::sync::Arc::new(rgba), compressed: None };
            let half = downsample(&image);
            assert_eq!((half.width, half.height), (width.max(2) / 2, height.max(2) / 2));
            assert_eq!(half.rgba.len(), (half.width * half.height * 4) as usize);
            let at = |x: u32, y: u32, c: u32| u32::from(image.rgba[((y.min(height - 1) * width + x.min(width - 1)) * 4 + c) as usize]);
            for (i, got) in half.rgba.iter().enumerate() {
                let (c, x, y) = (i as u32 % 4, i as u32 / 4 % half.width, i as u32 / 4 / half.width);
                let sum = at(2 * x, 2 * y, c) + at(2 * x + 1, 2 * y, c) + at(2 * x, 2 * y + 1, c) + at(2 * x + 1, 2 * y + 1, c);
                assert_eq!(u32::from(*got), (sum + 2) / 4, "{width}x{height} at {x} {y} {c}");
            }
        }
    }

    #[test]
    fn the_colour_controls_follow_darkplaces_ramp() {
        assert!((ColorControl::default().apply(Vec3::new(0.2, 0.5, 0.9)) - Vec3::new(0.2, 0.5, 0.9)).length() < 1e-6);
        let c = ColorControl { gamma: 1.125, contrast: 1.4, brightness: 0.1, boost: 2.0, saturation: 1.0 };
        for t in [0.0, 0.1, 0.5, 0.8, 1.0] {
            let got = c.apply(Vec3::splat(t)).x;
            assert!((got - darkplaces(t, 1.125, 1.4, 0.1, 2.0)).abs() < 1e-5, "{t}: {got}");
        }
        // The game's gamma 1.125 lifts the middle tones.
        assert!(ColorControl { gamma: 1.125, ..ColorControl::default() }.apply(Vec3::splat(0.5)).x > 0.5);
        // No saturation: grey by the luma.
        let grey = ColorControl { saturation: 0.0, ..ColorControl::default() }.apply(Vec3::new(1.0, 0.0, 0.0));
        assert!((grey - Vec3::splat(0.299)).length() < 1e-6);
    }

    #[test]
    fn the_graphics_api_setting_reads_back_and_falls_back_to_opengl() {
        for api in [GraphicsApi::Auto, GraphicsApi::Vulkan, GraphicsApi::Metal, GraphicsApi::Dx12, GraphicsApi::Gl] {
            assert_eq!(GraphicsApi::from_cvar(api.cvar()), api);
        }
        assert_eq!(GraphicsApi::from_cvar(" OpenGL "), GraphicsApi::Gl);
        assert_eq!(GraphicsApi::from_cvar("something"), GraphicsApi::Auto);
        // Automatic: the modern API first, OpenGL when it fails.
        assert_eq!(GraphicsApi::Auto.attempts(), vec![wgpu::Backends::PRIMARY, wgpu::Backends::GL]);
        assert_eq!(GraphicsApi::available()[0], GraphicsApi::Auto);
    }

    #[test]
    fn neutral_controls_skip_the_ramp_in_the_shaders() {
        // `grade` skips its powers on exactly these values.
        assert_eq!(ColorControl::default().uniform(), [[1.0, 1.0, 0.0, 1.0], [1.0, 0.0, 0.0, 0.0]]);
        assert_ne!(ColorControl { gamma: 1.125, ..ColorControl::default() }.uniform()[0], [1.0, 1.0, 0.0, 1.0]);
    }

    #[test]
    fn the_shaders_parse() {
        for (name, source) in [("world", format!("{}{GRADE_WGSL}", include_str!("world.wgsl"))), ("overlay", crate::overlay::shader_source())] {
            if let Err(e) = wgpu::naga::front::wgsl::parse_str(&source) {
                panic!("{name}: {}", e.emit_to_string(&source));
            }
        }
    }
}
