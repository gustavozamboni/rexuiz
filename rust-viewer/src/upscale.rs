//! `r_viewscale`: the world drawn at a fraction of the window's
//! resolution, then stretched over the frame with bilinear filtering, as
//! DarkPlaces' view framebuffer does. The HUD and the menus are drawn
//! afterwards at the full resolution, so only the 3D view loses detail.
//! At 1 (the default) nothing of this is used: the world is drawn straight
//! into the frame and no texture is kept.
//!
//! The same pass smooths the edges with FXAA (`r_fxaa`, the menu's
//! "Antialiasing: FXAA", off by default), at any scale: the world then
//! goes to a texture even at full size. The filter is the classic short
//! FXAA (Timothy Lottes' "FXAA 3.11" console form): along the local edge
//! direction from the four diagonal neighbours' luma, two or four taps
//! averaged, the wider blend kept unless it leaves the neighbours' luma
//! range. Pixels whose neighbours' luma range is below the quality
//! form's edge threshold are left alone, as FXAA 3.11 does: most of the
//! screen, which spares four taps there.
//!
//! Motion and damage blur (`r_motionblur`, `r_damageblur`, DarkPlaces'
//! ghost texture in `R_BlendView`) are drawn here too: the last frame's
//! world is laid over the new one with an opacity from
//! [`crate::motionblur`], then the result becomes the next ghost.

/// DarkPlaces' smallest scale (`R_GetScaledViewSize` bounds it to 1/32).
const MIN_SCALE: f32 = 0.03125;

/// The size the world is drawn at for a `width` × `height` window and
/// `r_viewscale` `scale` (bounded to 1/32..1, each side rounded up like
/// DarkPlaces' `ceil`); `None` at full size, when the world is drawn
/// straight into the frame.
pub fn scaled_size(width: u32, height: u32, scale: f32) -> Option<(u32, u32)> {
    if !scale.is_finite() || scale >= 1.0 {
        return None;
    }
    let scale = scale.max(MIN_SCALE);
    let side = |n: u32| ((n as f32 * scale).ceil() as u32).clamp(1, n.max(1));
    let size = (side(width), side(height));
    (size != (width, height)).then_some(size)
}

const SHADER: &str = r#"
@group(0) @binding(0) var picture: texture_2d<f32>;
@group(0) @binding(1) var smooth_sampler: sampler;

struct Out {
    @builtin(position) position: vec4<f32>,
    @location(0) uv: vec2<f32>,
};

// One triangle that covers the screen: vertices 0, 1, 2 at uv (0, 0),
// (2, 0) and (0, 2).
@vertex
fn vs_main(@builtin(vertex_index) i: u32) -> Out {
    let uv = vec2<f32>(f32((i << 1u) & 2u), f32(i & 2u));
    var out: Out;
    out.position = vec4<f32>(uv.x * 2.0 - 1.0, 1.0 - uv.y * 2.0, 0.0, 1.0);
    out.uv = uv;
    return out;
}

@fragment
fn fs_main(in: Out) -> @location(0) vec4<f32> {
    return textureSample(picture, smooth_sampler, in.uv);
}

fn tap(uv: vec2<f32>) -> vec3<f32> {
    return textureSampleLevel(picture, smooth_sampler, uv, 0.0).rgb;
}

fn luma(c: vec3<f32>) -> f32 {
    return dot(c, vec3<f32>(0.299, 0.587, 0.114));
}

@fragment
fn fs_fxaa(in: Out) -> @location(0) vec4<f32> {
    let px = 1.0 / vec2<f32>(textureDimensions(picture));
    let uv = in.uv;
    let nw = luma(tap(uv + vec2<f32>(-1.0, -1.0) * px));
    let ne = luma(tap(uv + vec2<f32>(1.0, -1.0) * px));
    let sw = luma(tap(uv + vec2<f32>(-1.0, 1.0) * px));
    let se = luma(tap(uv + vec2<f32>(1.0, 1.0) * px));
    let centre = tap(uv);
    let m = luma(centre);
    let low = min(m, min(min(nw, ne), min(sw, se)));
    let high = max(m, max(max(nw, ne), max(sw, se)));
    // FXAA 3.11's early exit (FXAA_QUALITY_EDGE_THRESHOLD 1/8,
    // FXAA_QUALITY_EDGE_THRESHOLD_MIN 1/32): a pixel whose neighbours
    // barely differ is no edge and stays as it is, sparing the four
    // taps along the edge on most of the screen.
    if high - low < max(1.0 / 32.0, high * (1.0 / 8.0)) {
        return vec4<f32>(centre, 1.0);
    }
    var dir = vec2<f32>(-((nw + ne) - (sw + se)), (nw + sw) - (ne + se));
    // FXAA_REDUCE_MUL 1/8, FXAA_REDUCE_MIN 1/128, FXAA_SPAN_MAX 8.
    let reduce = max((nw + ne + sw + se) * (0.25 / 8.0), 1.0 / 128.0);
    let scale = 1.0 / (min(abs(dir.x), abs(dir.y)) + reduce);
    dir = clamp(dir * scale, vec2<f32>(-8.0), vec2<f32>(8.0)) * px;
    let a = 0.5 * (tap(uv + dir * (1.0 / 3.0 - 0.5)) + tap(uv + dir * (2.0 / 3.0 - 0.5)));
    let b = a * 0.5 + 0.25 * (tap(uv - dir * 0.5) + tap(uv + dir * 0.5));
    let lb = luma(b);
    if lb < low || lb > high {
        return vec4<f32>(a, 1.0);
    }
    return vec4<f32>(b, 1.0);
}
"#;

/// The scaled world's colour and depth textures, for one size.
struct Target {
    size: (u32, u32),
    texture: wgpu::Texture,
    color: wgpu::TextureView,
    depth: wgpu::TextureView,
    group: wgpu::BindGroup,
    /// The last frame's world, while blurring, and its bind group; it
    /// holds a frame once one was copied (`ghosttexture_valid`).
    ghost: Option<(wgpu::Texture, wgpu::BindGroup, bool)>,
}

/// The upscale pass and, while the scale is below 1 or FXAA is on, its
/// textures.
pub struct Upscale {
    pipeline: wgpu::RenderPipeline,
    fxaa: wgpu::RenderPipeline,
    /// The ghost laid over the world at the blend constant's opacity.
    ghost: wgpu::RenderPipeline,
    layout: wgpu::BindGroupLayout,
    sampler: wgpu::Sampler,
    format: wgpu::TextureFormat,
    depth_format: wgpu::TextureFormat,
    samples: u32,
    target: Option<Target>,
}

impl Upscale {
    /// The pass for frames in `format`, with a depth buffer in
    /// `depth_format` for the world, of `samples` samples (the world's
    /// multisampling, resolved into the colour texture).
    pub fn new(device: &wgpu::Device, format: wgpu::TextureFormat, depth_format: wgpu::TextureFormat, samples: u32) -> Self {
        let module = device.create_shader_module(wgpu::ShaderModuleDescriptor { label: Some("upscale"), source: wgpu::ShaderSource::Wgsl(SHADER.into()) });
        let layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("upscale"),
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
            ],
        });
        let pipeline_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("upscale"),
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
        // `GL_SRC_ALPHA, GL_ONE_MINUS_SRC_ALPHA` with the colour's alpha
        // the blur's: here the blend constant.
        let constant = wgpu::BlendComponent { src_factor: wgpu::BlendFactor::Constant, dst_factor: wgpu::BlendFactor::OneMinusConstant, operation: wgpu::BlendOperation::Add };
        let ghost = pipeline("fs_main", Some(wgpu::BlendState { color: constant, alpha: constant }));
        let (fxaa, pipeline) = (pipeline("fs_fxaa", None), pipeline("fs_main", None));
        let sampler = device.create_sampler(&wgpu::SamplerDescriptor {
            label: Some("upscale"),
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            ..Default::default()
        });
        Self { pipeline, fxaa, ghost, layout, sampler, format, depth_format, samples, target: None }
    }

    /// The colour and depth views to draw the world into at `size`
    /// (from [`scaled_size`]), made again when the size changes.
    pub fn target(&mut self, device: &wgpu::Device, size: (u32, u32)) -> (wgpu::TextureView, wgpu::TextureView) {
        if self.target.as_ref().is_none_or(|t| t.size != size) {
            let color_usage = wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_SRC;
            let texture = self.texture(device, "scaled view", size, self.format, color_usage, 1);
            let color = texture.create_view(&Default::default());
            let depth = self.texture(device, "scaled depth", size, self.depth_format, wgpu::TextureUsages::RENDER_ATTACHMENT, self.samples).create_view(&Default::default());
            let group = self.group(device, &color);
            self.target = Some(Target { size, texture, color, depth, group, ghost: None });
        }
        let target = self.target.as_ref().expect("made above");
        (target.color.clone(), target.depth.clone())
    }

    fn texture(&self, device: &wgpu::Device, label: &str, size: (u32, u32), format: wgpu::TextureFormat, usage: wgpu::TextureUsages, sample_count: u32) -> wgpu::Texture {
        device.create_texture(&wgpu::TextureDescriptor {
            label: Some(label),
            size: wgpu::Extent3d { width: size.0, height: size.1, depth_or_array_layers: 1 },
            mip_level_count: 1,
            sample_count,
            dimension: wgpu::TextureDimension::D2,
            format,
            usage,
            view_formats: &[],
        })
    }

    fn group(&self, device: &wgpu::Device, view: &wgpu::TextureView) -> wgpu::BindGroup {
        device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("upscale"),
            layout: &self.layout,
            entries: &[
                wgpu::BindGroupEntry { binding: 0, resource: wgpu::BindingResource::TextureView(view) },
                wgpu::BindGroupEntry { binding: 1, resource: wgpu::BindingResource::Sampler(&self.sampler) },
            ],
        })
    }

    /// The blur, after the world was drawn into the target: `Some`
    /// opacity (0 to 1) lays the last frame over it, then keeps the result
    /// as the next ghost; `None` (no blur) frees the ghost.
    pub fn blur(&mut self, device: &wgpu::Device, encoder: &mut wgpu::CommandEncoder, alpha: Option<f32>) {
        let Some(size) = self.target.as_ref().map(|t| t.size) else { return };
        let Some(alpha) = alpha else {
            if let Some(t) = &mut self.target {
                t.ghost = None;
            }
            return;
        };
        if self.target.as_ref().is_some_and(|t| t.ghost.is_none()) {
            let usage = wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST;
            let texture = self.texture(device, "ghost", size, self.format, usage, 1);
            let group = self.group(device, &texture.create_view(&Default::default()));
            self.target.as_mut().expect("checked").ghost = Some((texture, group, false));
        }
        let target = self.target.as_mut().expect("checked");
        let (ghost, group, valid) = target.ghost.as_mut().expect("made above");
        if *valid && alpha > 0.0 {
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("motion blur"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: &target.color,
                    depth_slice: None,
                    resolve_target: None,
                    ops: wgpu::Operations { load: wgpu::LoadOp::Load, store: wgpu::StoreOp::Store },
                })],
                ..Default::default()
            });
            pass.set_pipeline(&self.ghost);
            pass.set_blend_constant(wgpu::Color { r: alpha.into(), g: alpha.into(), b: alpha.into(), a: alpha.into() });
            pass.set_bind_group(0, &*group, &[]);
            pass.draw(0..3, 0..1);
        }
        encoder.copy_texture_to_texture(target.texture.as_image_copy(), ghost.as_image_copy(), target.texture.size());
        *valid = true;
    }

    /// Free the textures (the scale is back to 1).
    pub fn release(&mut self) {
        self.target = None;
    }

    /// Stretch the scaled world over `view`, the whole frame, through
    /// FXAA with `fxaa`; nothing when no target was made.
    pub fn draw(&self, encoder: &mut wgpu::CommandEncoder, view: &wgpu::TextureView, fxaa: bool) {
        let Some(target) = &self.target else { return };
        let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some("upscale"),
            color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                view,
                depth_slice: None,
                resolve_target: None,
                ops: wgpu::Operations { load: wgpu::LoadOp::Clear(wgpu::Color::BLACK), store: wgpu::StoreOp::Store },
            })],
            ..Default::default()
        });
        pass.set_pipeline(if fxaa { &self.fxaa } else { &self.pipeline });
        pass.set_bind_group(0, &target.group, &[]);
        pass.draw(0..3, 0..1);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_view_scale_rounds_up_and_is_bounded() {
        assert_eq!(scaled_size(1920, 1080, 1.0), None);
        assert_eq!(scaled_size(1920, 1080, 1.5), None);
        assert_eq!(scaled_size(1920, 1080, f32::NAN), None);
        assert_eq!(scaled_size(1920, 1080, 0.5), Some((960, 540)));
        // ceil, as DarkPlaces: 1081 × 0.5 = 540.5.
        assert_eq!(scaled_size(1921, 1081, 0.5), Some((961, 541)));
        // Below 1/32 the scale stays at 1/32.
        assert_eq!(scaled_size(1920, 1080, 0.0), Some((60, 34)));
        assert_eq!(scaled_size(1, 1, 0.1), None);
    }

    #[test]
    fn the_shader_parses() {
        wgpu::naga::front::wgsl::parse_str(SHADER).unwrap();
    }
}
