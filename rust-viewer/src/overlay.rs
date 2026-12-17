//! 2D pictures drawn over the world, as DarkPlacesRM's `drawpic`: the
//! HUD's [`crate::hud::Pic`]s in console coordinates, each picture its own
//! texture, alpha-blended or added, without depth.

use std::collections::HashMap;

use bytemuck::{Pod, Zeroable};
use glam::Vec2;
use rexuiz_assets::image::Image;
use wgpu::util::DeviceExt;

use crate::hud::{Pic, Region, CONSOLE_HEIGHT};

#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
struct Vertex {
    position: [f32; 2],
    texcoord: [f32; 2],
    color: [f32; 4],
    /// The colour controls ([`crate::render::ColorControl::uniform`]).
    ramp: [f32; 4],
    saturation: [f32; 4],
}

const SHADER: &str = r"
struct In {
    @location(0) position: vec2<f32>,
    @location(1) texcoord: vec2<f32>,
    @location(2) color: vec4<f32>,
    @location(3) ramp: vec4<f32>,
    @location(4) saturation: vec4<f32>,
};
struct Out {
    @builtin(position) position: vec4<f32>,
    @location(0) texcoord: vec2<f32>,
    @location(1) color: vec4<f32>,
    @location(2) ramp: vec4<f32>,
    @location(3) saturation: vec4<f32>,
};
@group(0) @binding(0) var picture: texture_2d<f32>;
@group(0) @binding(1) var picture_sampler: sampler;

@vertex
fn vs_main(v: In) -> Out {
    return Out(vec4<f32>(v.position, 0.0, 1.0), v.texcoord, v.color, v.ramp, v.saturation);
}

@fragment
fn fs_main(v: Out) -> @location(0) vec4<f32> {
    let c = textureSample(picture, picture_sampler, v.texcoord) * v.color;
    return vec4<f32>(grade(c.rgb, v.ramp, v.saturation.x), c.a);
}
";

/// The pictures' shader with the colour curve.
pub fn shader_source() -> String {
    format!("{SHADER}{}", crate::render::GRADE_WGSL)
}

/// A loaded picture: its texture's bind group.
struct Picture {
    group: wgpu::BindGroup,
    /// In texels.
    size: Vec2,
}

pub struct Overlay {
    blend: wgpu::RenderPipeline,
    additive: wgpu::RenderPipeline,
    layout: wgpu::BindGroupLayout,
    sampler: wgpu::Sampler,
    pictures: HashMap<String, Picture>,
}

impl Overlay {
    pub fn new(device: &wgpu::Device, format: wgpu::TextureFormat) -> Self {
        let layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("picture"),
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
        let source = shader_source();
        let module = device.create_shader_module(wgpu::ShaderModuleDescriptor { label: Some("overlay"), source: wgpu::ShaderSource::Wgsl(source.into()) });
        let pipeline_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("overlay"),
            bind_group_layouts: &[Some(&layout)],
            immediate_size: 0,
        });
        let attributes = wgpu::vertex_attr_array![0 => Float32x2, 1 => Float32x2, 2 => Float32x4, 3 => Float32x4, 4 => Float32x4];
        let pipeline = |blend: wgpu::BlendState| {
            device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                label: Some("overlay"),
                layout: Some(&pipeline_layout),
                vertex: wgpu::VertexState {
                    module: &module,
                    entry_point: Some("vs_main"),
                    compilation_options: Default::default(),
                    buffers: &[Some(wgpu::VertexBufferLayout {
                        array_stride: std::mem::size_of::<Vertex>() as u64,
                        step_mode: wgpu::VertexStepMode::Vertex,
                        attributes: &attributes,
                    })],
                },
                primitive: Default::default(),
                depth_stencil: None,
                multisample: Default::default(),
                fragment: Some(wgpu::FragmentState {
                    module: &module,
                    entry_point: Some("fs_main"),
                    compilation_options: Default::default(),
                    targets: &[Some(wgpu::ColorTargetState { format, blend: Some(blend), write_mask: wgpu::ColorWrites::ALL })],
                }),
                multiview_mask: None,
                cache: None,
            })
        };
        let component = |src, dst| wgpu::BlendComponent { src_factor: src, dst_factor: dst, operation: wgpu::BlendOperation::Add };
        use wgpu::BlendFactor as F;
        // `DRAWFLAG_NORMAL` blends by alpha; `DRAWFLAG_ADDITIVE` adds the
        // colour scaled by alpha.
        let blend = pipeline(wgpu::BlendState::ALPHA_BLENDING);
        let additive = pipeline(wgpu::BlendState { color: component(F::SrcAlpha, F::One), alpha: component(F::Zero, F::One) });
        let sampler = device.create_sampler(&wgpu::SamplerDescriptor {
            label: Some("picture"),
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            ..Default::default()
        });
        Self { blend, additive, layout, sampler, pictures: HashMap::new() }
    }

    /// Upload decoded pictures by name.
    pub fn load(&mut self, device: &wgpu::Device, queue: &wgpu::Queue, images: &[(String, Image)]) {
        for (name, image) in images {
            let texture = device.create_texture_with_data(
                queue,
                &wgpu::TextureDescriptor {
                    label: Some(name),
                    size: wgpu::Extent3d { width: image.width, height: image.height, depth_or_array_layers: 1 },
                    mip_level_count: 1,
                    sample_count: 1,
                    dimension: wgpu::TextureDimension::D2,
                    format: wgpu::TextureFormat::Rgba8Unorm,
                    usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
                    view_formats: &[],
                },
                wgpu::util::TextureDataOrder::LayerMajor,
                &image.rgba,
            );
            let view = texture.create_view(&Default::default());
            let group = device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some(name),
                layout: &self.layout,
                entries: &[
                    wgpu::BindGroupEntry { binding: 0, resource: wgpu::BindingResource::TextureView(&view) },
                    wgpu::BindGroupEntry { binding: 1, resource: wgpu::BindingResource::Sampler(&self.sampler) },
                ],
            });
            self.pictures.insert(name.clone(), Picture { group, size: Vec2::new(image.width as f32, image.height as f32) });
        }
    }

    /// The loaded picture for `name`: the first of its `|`-separated
    /// alternatives that is loaded.
    fn find(&self, name: &str) -> Option<&Picture> {
        name.split('|').find_map(|n| self.pictures.get(n))
    }

    /// Draw `pics` over `view` on a console `width` units wide, through
    /// the colour controls `color`.
    pub fn draw(&self, device: &wgpu::Device, encoder: &mut wgpu::CommandEncoder, view: &wgpu::TextureView, pics: &[Pic], width: f32, color: &crate::render::ColorControl) {
        let [ramp, saturation] = color.uniform();
        let drawn: Vec<(&Pic, &Picture)> = pics.iter().filter_map(|p| Some((p, self.find(&p.name)?))).collect();
        if drawn.is_empty() {
            return;
        }
        let ndc = |p: Vec2| [p.x / width * 2.0 - 1.0, 1.0 - p.y / CONSOLE_HEIGHT * 2.0];
        let mut vertices = Vec::with_capacity(drawn.len() * 6);
        for (pic, picture) in &drawn {
            let color = [pic.color.x, pic.color.y, pic.color.z, pic.alpha];
            let (a, b) = (pic.pos, pic.pos + pic.size);
            let (lo, hi) = match pic.region {
                Region::Whole | Region::Turned(_) | Region::Quad { .. } => (Vec2::ZERO, Vec2::ONE),
                Region::Glyph { ch, width } => glyph_cell(ch, width, picture.size),
                Region::Corner(part) => (Vec2::ZERO, part),
            };
            // The texture's corners, clockwise from its top left; a turned
            // picture's box corner takes the one `k` before it.
            let uv = [[lo.x, lo.y], [hi.x, lo.y], [hi.x, hi.y], [lo.x, hi.y]];
            let k = if let Region::Turned(k) = pic.region { usize::from(k % 4) } else { 0 };
            let at = |corner: usize| uv[(corner + 4 - k) % 4];
            let corner = |x: f32, y: f32, [u, v]: [f32; 2]| Vertex { position: ndc(Vec2::new(x, y)), texcoord: [u, v], color, ramp, saturation };
            let (tl, tr, br, bl) = match pic.region {
                Region::Quad { corners: c, uv: t } => {
                    let v = |i: usize| corner(c[i].x, c[i].y, t[i].to_array());
                    (v(0), v(1), v(2), v(3))
                }
                _ => (corner(a.x, a.y, at(0)), corner(b.x, a.y, at(1)), corner(b.x, b.y, at(2)), corner(a.x, b.y, at(3))),
            };
            vertices.extend([tl, bl, tr, tr, bl, br]);
        }
        let buffer = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("overlay"),
            contents: bytemuck::cast_slice(&vertices),
            usage: wgpu::BufferUsages::VERTEX,
        });
        let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some("overlay"),
            color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                view,
                depth_slice: None,
                resolve_target: None,
                ops: wgpu::Operations { load: wgpu::LoadOp::Load, store: wgpu::StoreOp::Store },
            })],
            ..Default::default()
        });
        pass.set_vertex_buffer(0, buffer.slice(..));
        for (i, (pic, picture)) in drawn.iter().enumerate() {
            pass.set_pipeline(if pic.additive { &self.additive } else { &self.blend });
            pass.set_bind_group(0, &picture.group, &[]);
            let first = i as u32 * 6;
            pass.draw(first..first + 6, 0..1);
        }
    }
}

/// The texture coordinates of character `ch` in a 16 by 16 font sheet of
/// `size` texels (`DrawQ_String_Scale`): the left `width` of its cell,
/// shrunk by half a texel on each side, so linear filtering never reads
/// the next character.
fn glyph_cell(ch: u8, width: f32, size: Vec2) -> (Vec2, Vec2) {
    let inset = Vec2::splat(0.5) / size.max(Vec2::ONE);
    let lo = Vec2::new(f32::from(ch & 15), f32::from(ch >> 4)) * 0.0625 + inset;
    (lo, lo + Vec2::new(0.0625 * width, 0.0625) - 2.0 * inset)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn characters_come_from_their_cell_of_the_font_sheet() {
        let (lo, hi) = glyph_cell(b'1', 1.0, Vec2::splat(256.0));
        // '1' is 0x31: column 1, row 3.
        assert!((lo - Vec2::new(1.0 / 16.0 + 0.5 / 256.0, 3.0 / 16.0 + 0.5 / 256.0)).length() < 1e-6);
        assert!((hi - lo - Vec2::splat(1.0 / 16.0 - 1.0 / 256.0)).length() < 1e-6);
    }
}
