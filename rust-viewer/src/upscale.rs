//! `r_viewscale`: the world drawn at a fraction of the window's
//! resolution, then stretched over the frame with bilinear filtering, as
//! DarkPlaces' view framebuffer does. The HUD and the menus are drawn
//! afterwards at the full resolution, so only the 3D view loses detail.
//! At 1 (the default) nothing of this is used: the world is drawn straight
//! into the frame and no texture is kept.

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
"#;

/// The scaled world's colour and depth textures, for one size.
struct Target {
    size: (u32, u32),
    color: wgpu::TextureView,
    depth: wgpu::TextureView,
    group: wgpu::BindGroup,
}

/// The upscale pass and, while the scale is below 1, its textures.
pub struct Upscale {
    pipeline: wgpu::RenderPipeline,
    layout: wgpu::BindGroupLayout,
    sampler: wgpu::Sampler,
    format: wgpu::TextureFormat,
    depth_format: wgpu::TextureFormat,
    target: Option<Target>,
}

impl Upscale {
    /// The pass for frames in `format`, with a depth buffer in
    /// `depth_format` for the world.
    pub fn new(device: &wgpu::Device, format: wgpu::TextureFormat, depth_format: wgpu::TextureFormat) -> Self {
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
        let pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("upscale"),
            layout: Some(&pipeline_layout),
            vertex: wgpu::VertexState { module: &module, entry_point: Some("vs_main"), compilation_options: Default::default(), buffers: &[] },
            primitive: Default::default(),
            depth_stencil: None,
            multisample: Default::default(),
            fragment: Some(wgpu::FragmentState {
                module: &module,
                entry_point: Some("fs_main"),
                compilation_options: Default::default(),
                targets: &[Some(wgpu::ColorTargetState { format, blend: None, write_mask: wgpu::ColorWrites::ALL })],
            }),
            multiview_mask: None,
            cache: None,
        });
        let sampler = device.create_sampler(&wgpu::SamplerDescriptor {
            label: Some("upscale"),
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            ..Default::default()
        });
        Self { pipeline, layout, sampler, format, depth_format, target: None }
    }

    /// The colour and depth views to draw the world into at `size`
    /// (from [`scaled_size`]), made again when the size changes.
    pub fn target(&mut self, device: &wgpu::Device, size: (u32, u32)) -> (wgpu::TextureView, wgpu::TextureView) {
        if self.target.as_ref().is_none_or(|t| t.size != size) {
            let texture = |label, format, usage| {
                device
                    .create_texture(&wgpu::TextureDescriptor {
                        label: Some(label),
                        size: wgpu::Extent3d { width: size.0, height: size.1, depth_or_array_layers: 1 },
                        mip_level_count: 1,
                        sample_count: 1,
                        dimension: wgpu::TextureDimension::D2,
                        format,
                        usage,
                        view_formats: &[],
                    })
                    .create_view(&Default::default())
            };
            let color = texture("scaled view", self.format, wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::TEXTURE_BINDING);
            let depth = texture("scaled depth", self.depth_format, wgpu::TextureUsages::RENDER_ATTACHMENT);
            let group = device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some("upscale"),
                layout: &self.layout,
                entries: &[
                    wgpu::BindGroupEntry { binding: 0, resource: wgpu::BindingResource::TextureView(&color) },
                    wgpu::BindGroupEntry { binding: 1, resource: wgpu::BindingResource::Sampler(&self.sampler) },
                ],
            });
            self.target = Some(Target { size, color, depth, group });
        }
        let target = self.target.as_ref().expect("made above");
        (target.color.clone(), target.depth.clone())
    }

    /// Free the textures (the scale is back to 1).
    pub fn release(&mut self) {
        self.target = None;
    }

    /// Stretch the scaled world over `view`, the whole frame; nothing when
    /// no target was made.
    pub fn draw(&self, encoder: &mut wgpu::CommandEncoder, view: &wgpu::TextureView) {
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
        pass.set_pipeline(&self.pipeline);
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
