//! Bloom (`r_bloom`, off by default; DarkPlaces `R_Bloom_MakeTexture` and
//! the postprocess shader's `USEBLOOM`): bright parts of the 3D view glow
//! onto their surroundings.
//!
//! 1. The world (the post pass's texture, [`crate::upscale`]) is scaled
//!    down to `r_bloom_resolution` (640) pixels wide, at most the view's
//!    width, keeping its shape (`r_bloom_colorscale` 1,
//!    `r_bloom_colorexponent` 1: no squaring).
//! 2. It is blurred along y, then x, over `range = r_bloom_blur (4) ×
//!    width / r_bloom_resolution` texels each way, each tap weighted
//!    `brighten / (2 range + 1) × (1 − x² / range²)` (the "dot particle"),
//!    with `brighten = √r_bloom_brighten (2) × 3 range / (2 range − 1)`.
//! 3. It is added over the frame less `r_bloom_colorsubtract` (0.125),
//!    before the HUD.
//!
//! Not ported: `r_bloom_scenebrightness` (1) and the HDR path.

/// `r_bloom_resolution`, `r_bloom_blur`, `r_bloom_brighten`,
/// `r_bloom_colorsubtract`: DarkPlaces' defaults, which Rexuiz keeps.
const RESOLUTION: u32 = 640;
const BLUR: u32 = 4;
const BRIGHTEN: f32 = 2.0;
const SUBTRACT: f32 = 0.125;

const SHADER: &str = r#"
@group(0) @binding(0) var picture: texture_2d<f32>;
@group(0) @binding(1) var smooth_sampler: sampler;
// step: one texel along the blur, in uv; range in texels; brighten;
// subtract.
struct Params {
    step: vec2<f32>,
    range: f32,
    brighten: f32,
    subtract: f32,
};
@group(0) @binding(2) var<uniform> params: Params;

struct Out {
    @builtin(position) position: vec4<f32>,
    @location(0) uv: vec2<f32>,
};

@vertex
fn vs_main(@builtin(vertex_index) i: u32) -> Out {
    let uv = vec2<f32>(f32((i << 1u) & 2u), f32(i & 2u));
    var out: Out;
    out.position = vec4<f32>(uv.x * 2.0 - 1.0, 1.0 - uv.y * 2.0, 0.0, 1.0);
    out.uv = uv;
    return out;
}

@fragment
fn fs_down(in: Out) -> @location(0) vec4<f32> {
    return vec4<f32>(textureSampleLevel(picture, smooth_sampler, in.uv, 0.0).rgb, 1.0);
}

@fragment
fn fs_blur(in: Out) -> @location(0) vec4<f32> {
    let range = i32(params.range);
    var sum = vec3<f32>(0.0);
    for (var x = -range; x <= range; x++) {
        var w = params.brighten / f32(range * 2 + 1);
        if range >= 1 {
            w *= 1.0 - f32(x * x) / f32(range * range);
        }
        sum += w * textureSampleLevel(picture, smooth_sampler, in.uv + params.step * f32(x), 0.0).rgb;
    }
    return vec4<f32>(sum, 1.0);
}

@fragment
fn fs_add(in: Out) -> @location(0) vec4<f32> {
    let c = textureSampleLevel(picture, smooth_sampler, in.uv, 0.0).rgb - vec3<f32>(params.subtract);
    return vec4<f32>(max(c, vec3<f32>(0.0)), 1.0);
}
"#;

/// The bloom's size for a view `width` × `height`: `r_bloom_resolution`
/// wide at most, the view's shape (DarkPlaces' integer rounding).
pub fn size(width: u32, height: u32) -> (u32, u32) {
    let w = RESOLUTION.min(width).max(1);
    let h = (u64::from(w) * u64::from(height) / u64::from(width.max(1))) as u32;
    (w, h.clamp(1, height.max(1)))
}

/// The blur's reach in texels and the taps' brightening for a bloom `width`
/// texels wide.
pub fn blur(width: u32) -> (u32, f32) {
    let range = BLUR * width / RESOLUTION;
    let mut brighten = BRIGHTEN.sqrt();
    if range >= 1 {
        brighten *= (3 * range) as f32 / (2 * range - 1) as f32;
    }
    (range, brighten)
}

/// The two half-size textures the blur goes back and forth between.
struct Textures {
    size: (u32, u32),
    a: wgpu::TextureView,
    b: wgpu::TextureView,
}

pub struct Bloom {
    layout: wgpu::BindGroupLayout,
    sampler: wgpu::Sampler,
    down: wgpu::RenderPipeline,
    blur: wgpu::RenderPipeline,
    add: wgpu::RenderPipeline,
    /// The parameters for the scale-down and the sum, the vertical blur
    /// and the horizontal one.
    params: [wgpu::Buffer; 3],
    format: wgpu::TextureFormat,
    textures: Option<Textures>,
}

impl Bloom {
    /// The passes for frames in `format`.
    pub fn new(device: &wgpu::Device, format: wgpu::TextureFormat) -> Self {
        let module = device.create_shader_module(wgpu::ShaderModuleDescriptor { label: Some("bloom"), source: wgpu::ShaderSource::Wgsl(SHADER.into()) });
        let entry = |binding, ty| wgpu::BindGroupLayoutEntry { binding, visibility: wgpu::ShaderStages::FRAGMENT, ty, count: None };
        let layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("bloom"),
            entries: &[
                entry(
                    0,
                    wgpu::BindingType::Texture {
                        sample_type: wgpu::TextureSampleType::Float { filterable: true },
                        view_dimension: wgpu::TextureViewDimension::D2,
                        multisampled: false,
                    },
                ),
                entry(1, wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering)),
                entry(2, wgpu::BindingType::Buffer { ty: wgpu::BufferBindingType::Uniform, has_dynamic_offset: false, min_binding_size: None }),
            ],
        });
        let pipeline_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("bloom"),
            bind_group_layouts: &[Some(&layout)],
            immediate_size: 0,
        });
        let pipeline = |entry: &str, blend: Option<wgpu::BlendState>| {
            device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                label: Some(entry),
                layout: Some(&pipeline_layout),
                vertex: wgpu::VertexState { module: &module, entry_point: Some("vs_main"), compilation_options: Default::default(), buffers: &[] },
                primitive: Default::default(),
                depth_stencil: None,
                multisample: Default::default(),
                fragment: Some(wgpu::FragmentState {
                    module: &module,
                    entry_point: Some(entry),
                    compilation_options: Default::default(),
                    targets: &[Some(wgpu::ColorTargetState { format, blend, write_mask: wgpu::ColorWrites::ALL })],
                }),
                multiview_mask: None,
                cache: None,
            })
        };
        let one = wgpu::BlendComponent { src_factor: wgpu::BlendFactor::One, dst_factor: wgpu::BlendFactor::One, operation: wgpu::BlendOperation::Add };
        let add = pipeline("fs_add", Some(wgpu::BlendState { color: one, alpha: one }));
        let (down, blur) = (pipeline("fs_down", None), pipeline("fs_blur", None));
        let sampler = device.create_sampler(&wgpu::SamplerDescriptor {
            label: Some("bloom"),
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            ..Default::default()
        });
        let params = std::array::from_fn(|_| {
            device.create_buffer(&wgpu::BufferDescriptor {
                label: Some("bloom"),
                size: 32,
                usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
                mapped_at_creation: false,
            })
        });
        Self { layout, sampler, down, blur, add, params, format, textures: None }
    }

    fn group(&self, device: &wgpu::Device, view: &wgpu::TextureView, params: &wgpu::Buffer) -> wgpu::BindGroup {
        device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("bloom"),
            layout: &self.layout,
            entries: &[
                wgpu::BindGroupEntry { binding: 0, resource: wgpu::BindingResource::TextureView(view) },
                wgpu::BindGroupEntry { binding: 1, resource: wgpu::BindingResource::Sampler(&self.sampler) },
                wgpu::BindGroupEntry { binding: 2, resource: params.as_entire_binding() },
            ],
        })
    }

    /// Make the glow of `source` (the world, `source_size` pixels) and add
    /// it over `frame`.
    pub fn draw(&mut self, device: &wgpu::Device, queue: &wgpu::Queue, encoder: &mut wgpu::CommandEncoder, source: &wgpu::TextureView, source_size: (u32, u32), frame: &wgpu::TextureView) {
        let size = size(source_size.0, source_size.1);
        if self.textures.as_ref().is_none_or(|t| t.size != size) {
            let texture = || {
                device
                    .create_texture(&wgpu::TextureDescriptor {
                        label: Some("bloom"),
                        size: wgpu::Extent3d { width: size.0, height: size.1, depth_or_array_layers: 1 },
                        mip_level_count: 1,
                        sample_count: 1,
                        dimension: wgpu::TextureDimension::D2,
                        format: self.format,
                        usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::TEXTURE_BINDING,
                        view_formats: &[],
                    })
                    .create_view(&Default::default())
            };
            self.textures = Some(Textures { size, a: texture(), b: texture() });
        }
        let (range, brighten) = blur(size.0);
        let params = |step: [f32; 2]| {
            let words = [step[0], step[1], range as f32, brighten, SUBTRACT, 0.0, 0.0, 0.0];
            words.iter().flat_map(|w| w.to_ne_bytes()).collect::<Vec<u8>>()
        };
        queue.write_buffer(&self.params[0], 0, &params([0.0, 0.0]));
        queue.write_buffer(&self.params[1], 0, &params([0.0, 1.0 / size.1 as f32]));
        queue.write_buffer(&self.params[2], 0, &params([1.0 / size.0 as f32, 0.0]));
        let t = self.textures.as_ref().expect("made above");
        // Down to A, blurred along y into B, along x back into A, added
        // to the frame.
        let steps = [
            (&self.down, self.group(device, source, &self.params[0]), &t.a, false),
            (&self.blur, self.group(device, &t.a, &self.params[1]), &t.b, false),
            (&self.blur, self.group(device, &t.b, &self.params[2]), &t.a, false),
            (&self.add, self.group(device, &t.a, &self.params[0]), frame, true),
        ];
        for (pipeline, group, target, keep) in steps {
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("bloom"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: target,
                    depth_slice: None,
                    resolve_target: None,
                    ops: wgpu::Operations { load: if keep { wgpu::LoadOp::Load } else { wgpu::LoadOp::Clear(wgpu::Color::BLACK) }, store: wgpu::StoreOp::Store },
                })],
                ..Default::default()
            });
            pass.set_pipeline(pipeline);
            pass.set_bind_group(0, &group, &[]);
            pass.draw(0..3, 0..1);
        }
    }

    /// Free the textures (bloom turned off).
    pub fn release(&mut self) {
        self.textures = None;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_bloom_is_640_wide_and_blurs_4_texels() {
        assert_eq!(size(1920, 1080), (640, 360));
        assert_eq!(size(320, 240), (320, 240));
        // 4 × 640 / 640; √2 × 12 / 7.
        let (range, brighten) = blur(640);
        assert_eq!(range, 4);
        assert!((brighten - 2.0f32.sqrt() * 12.0 / 7.0).abs() < 1e-5);
        // A small view: 4 × 320 / 640 = 2.
        assert_eq!(blur(320).0, 2);
        assert_eq!(blur(100), (0, 2.0f32.sqrt()));
    }

    #[test]
    fn the_shader_parses() {
        wgpu::naga::front::wgsl::parse_str(SHADER).unwrap();
    }
}
